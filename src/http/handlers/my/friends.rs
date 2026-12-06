use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Friendship, FriendshipStatus, InboxMessage, User};

#[derive(Serialize)]
struct FriendItem {
    friendship_id: i64,
    user_id: i64,
    username: String,
    is_online: bool,
    online_location: String,
    last_seen: String,
}

#[derive(Serialize)]
struct PendingInvite {
    invitation_id: i64,
    sender_id: i64,
    sender_name: String,
    created_at: String,
}

#[laravel::query]
pub struct InvitationQuery {
    #[serde(alias = "InvitationID", alias = "invitationid")]
    pub invitation_id: Option<i64>,
    #[serde(alias = "RecipientID", alias = "recipientid", alias = "UserID", alias = "userid")]
    pub recipient_id: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct DeleteFriendForm {
    #[validate(required)]
    pub friendship_id: i64,
}

#[laravel::input]
#[validate(anyone)]
pub struct InvitationActionForm {
    #[validate(required, one_of("send", "accept", "decline", "accept_all", "decline_all"))]
    pub action: String,
    pub invitation_id: Option<i64>,
    pub recipient_id: Option<i64>,
    #[validate(max_length(1000))]
    pub message: Option<String>,
}

pub async fn show_edit_friends(auth: Auth<User>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/EditFriends.aspx").into_response());
    };

    let now = laravel::now().timestamp();
    let accepted = Friendship::query()
        .filter(
            Friendship::status.eq(FriendshipStatus::Accepted)
                & (Friendship::requester_id.eq(current_user.id) | Friendship::recipient_id.eq(current_user.id)),
        )
        .with((Friendship::requester, Friendship::recipient))
        .order_by(Friendship::updated_at.desc())
        .get()
        .await?;

    let friends: Vec<FriendItem> = accepted
        .into_iter()
        .map(|f| {
            let other = if f.requester_id == current_user.id {
                &*f.recipient
            } else {
                &*f.requester
            };
            let is_online = crate::presence::is_online(other.id, other.last_seen_at, now);
            let online_location = crate::presence::online_location_label(other.id, "Web Site");
            let last_seen = other
                .last_seen_at
                .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
                .unwrap_or_else(|| "Never".to_owned());
            FriendItem {
                friendship_id: f.id,
                user_id: other.id,
                username: other.username.clone(),
                is_online,
                online_location,
                last_seen,
            }
        })
        .collect();

    let incoming = Friendship::query()
        .filter(
            Friendship::recipient_id.eq(current_user.id) & Friendship::status.eq(FriendshipStatus::Pending),
        )
        .with(Friendship::requester)
        .order_by(Friendship::created_at.desc())
        .get()
        .await?;

    let pending: Vec<PendingInvite> = incoming
        .into_iter()
        .map(|f| PendingInvite {
            invitation_id: f.id,
            sender_id: f.requester_id,
            sender_name: f.requester.username.clone(),
            created_at: f.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
        })
        .collect();

    let friend_count = friends.len();

    Ok(view(
        "my.edit_friends",
        data! {
            current_user,
            friends,
            friend_count,
            pending,
        },
    )
    .into_response())
}

pub async fn delete_friend(
    auth: Auth<User>,
    Valid(form): Valid<DeleteFriendForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/EditFriends.aspx").into_response());
    };

    if let Some(f) = Friendship::find(form.friendship_id).await?
        && (f.requester_id == current_user.id || f.recipient_id == current_user.id)
    {
        let other_id = if f.requester_id == current_user.id {
            f.recipient_id
        } else {
            f.requester_id
        };
        f.delete().await?;
        let _ = crate::badges::sync_user_badges(&current_user).await;
        if let Ok(Some(other)) = User::find(other_id).await {
            let _ = crate::badges::sync_user_badges(&other).await;
        }
    }

    Ok(Redirect::to("/My/EditFriends.aspx").into_response())
}

pub async fn show_invitation(
    auth: Auth<User>,
    Query(query): Query<InvitationQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/EditFriends.aspx").into_response());
    };

    if let Some(inv_id) = query.invitation_id {
        let Some(inv) = Friendship::query()
            .filter(Friendship::id.eq(inv_id))
            .with((Friendship::requester, Friendship::recipient))
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        if inv.recipient_id != current_user.id && inv.requester_id != current_user.id {
            return Err(laravel::abort(403));
        }

        let can_respond = inv.recipient_id == current_user.id && inv.status == FriendshipStatus::Pending;
        let sender_id = inv.requester_id;
        let sender_name = inv.requester.username.clone();
        let date_sent = inv.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string();
        let status_label = match inv.status {
            FriendshipStatus::Pending => "Pending",
            FriendshipStatus::Accepted => "Accepted",
            FriendshipStatus::Declined => "Declined",
        };

        let body = InboxMessage::query()
            .filter(
                InboxMessage::sender_id.eq(inv.requester_id)
                    & InboxMessage::recipient_id.eq(inv.recipient_id)
                    & InboxMessage::subject.eq("Friend Request"),
            )
            .order_by(InboxMessage::created_at.desc())
            .first()
            .await?
            .map(|m| m.body)
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| format!("{sender_name} has invited you to be friends on ROBLOX."));

        return Ok(view(
            "my.friend_invitation",
            data! {
                current_user,
                mode => "existing",
                invitation_id => inv.id,
                sender_id,
                sender_name,
                date_sent,
                can_respond,
                status_label,
                body,
                confirmation => None::<String>,
            },
        )
        .into_response());
    }

    let Some(recipient_id) = query.recipient_id else {
        return Ok(Redirect::to("/My/EditFriends.aspx").into_response());
    };

    if recipient_id == current_user.id {
        return Ok(Redirect::to("/User.aspx").into_response());
    }

    let Some(recipient) = User::find(recipient_id).await? else {
        return Err(laravel::abort(404));
    };

    let existing = Friendship::query()
        .filter(
            (Friendship::requester_id.eq(current_user.id) & Friendship::recipient_id.eq(recipient.id))
                | (Friendship::requester_id.eq(recipient.id) & Friendship::recipient_id.eq(current_user.id)),
        )
        .first()
        .await?;

    if let Some(f) = existing {
        let msg = match f.status {
            FriendshipStatus::Accepted => format!("You are already friends with {}.", recipient.username),
            FriendshipStatus::Pending => format!("A friend request with {} is already pending.", recipient.username),
            FriendshipStatus::Declined => String::new(),
        };
        if !msg.is_empty() {
            return Ok(view(
                "my.friend_invitation",
                data! {
                    current_user,
                    mode => "confirmed",
                    confirmation => Some(msg),
                },
            )
            .into_response());
        }
    }

    Ok(view(
        "my.friend_invitation",
        data! {
            current_user,
            mode => "compose",
            recipient_id => recipient.id,
            recipient_name => recipient.username,
            confirmation => None::<String>,
        },
    )
    .into_response())
}

pub async fn handle_invitation(
    auth: Auth<User>,
    Valid(form): Valid<InvitationActionForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/EditFriends.aspx").into_response());
    };

    match form.action.as_str() {
        "accept" | "decline" => {
            let Some(inv_id) = form.invitation_id else {
                return Err(laravel::abort(400));
            };
            let Some(mut inv) = Friendship::find(inv_id).await? else {
                return Err(laravel::abort(404));
            };
            if inv.recipient_id != current_user.id {
                return Err(laravel::abort(403));
            }
            if inv.status != FriendshipStatus::Pending {
                return Ok(Redirect::to("/My/EditFriends.aspx").into_response());
            }
            let new_status = if form.action == "accept" {
                FriendshipStatus::Accepted
            } else {
                FriendshipStatus::Declined
            };
            let requester_id = inv.requester_id;
            update!(inv { status: new_status }).await?;
            if new_status == FriendshipStatus::Accepted {
                let _ = crate::badges::sync_user_badges(&current_user).await;
                if let Ok(Some(requester)) = User::find(requester_id).await {
                    let _ = crate::badges::sync_user_badges(&requester).await;
                }
            }
            Ok(Redirect::to("/My/EditFriends.aspx").into_response())
        }
        "accept_all" | "decline_all" => {
            let new_status = if form.action == "accept_all" {
                FriendshipStatus::Accepted
            } else {
                FriendshipStatus::Declined
            };
            let pending = Friendship::query()
                .filter(
                    Friendship::recipient_id.eq(current_user.id)
                        & Friendship::status.eq(FriendshipStatus::Pending),
                )
                .get()
                .await?;
            for mut inv in pending {
                let requester_id = inv.requester_id;
                update!(inv { status: new_status }).await?;
                if new_status == FriendshipStatus::Accepted
                    && let Ok(Some(requester)) = User::find(requester_id).await
                {
                    let _ = crate::badges::sync_user_badges(&requester).await;
                }
            }
            if new_status == FriendshipStatus::Accepted {
                let _ = crate::badges::sync_user_badges(&current_user).await;
            }
            Ok(Redirect::to("/User.aspx").into_response())
        }
        "send" => {
            let Some(recipient_id) = form.recipient_id else {
                return Err(laravel::abort(400));
            };
            if recipient_id == current_user.id {
                return Ok(Redirect::to("/User.aspx").into_response());
            }
            let Some(recipient) = User::find(recipient_id).await? else {
                return Err(laravel::abort(404));
            };

            let existing = Friendship::query()
                .filter(
                    (Friendship::requester_id.eq(current_user.id) & Friendship::recipient_id.eq(recipient.id))
                        | (Friendship::requester_id.eq(recipient.id) & Friendship::recipient_id.eq(current_user.id)),
                )
                .first()
                .await?;

            match existing {
                Some(mut f) if f.status == FriendshipStatus::Declined => {
                    update!(f {
                        requester_id: current_user.id,
                        recipient_id: recipient.id,
                        status: FriendshipStatus::Pending,
                    })
                    .await?;
                }
                None => {
                    create!(Friendship {
                        requester_id: current_user.id,
                        recipient_id: recipient.id,
                        status: FriendshipStatus::Pending,
                    })
                    .await?;
                }
                Some(_) => {}
            }

            let note = form.message.unwrap_or_default().trim().to_owned();
            let body = if note.is_empty() {
                format!("{} would like to be your friend on ROBLOX!", current_user.username)
            } else {
                note
            };
            create!(InboxMessage {
                sender_id: current_user.id,
                recipient_id: recipient.id,
                subject: "Friend Request",
                body,
                is_read: false,
                is_archived: false,
                is_system: false,
            })
            .await?;

            let confirmation = format!("Your friend request has been sent to {}.", recipient.username);
            Ok(view(
                "my.friend_invitation",
                data! {
                    current_user,
                    mode => "confirmed",
                    confirmation => Some(confirmation),
                },
            )
            .into_response())
        }
        _ => Ok(Redirect::to("/My/EditFriends.aspx").into_response()),
    }
}
