use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::{Friendship, FriendshipStatus, InboxMessage, User};

const INBOX_PAGE_SIZE: u64 = 20;

#[laravel::query]
pub struct InboxQuery {
    #[serde(alias = "p", alias = "Page")]
    pub page: Option<u64>,
    #[serde(alias = "Sort")]
    pub sort: Option<String>,
}

#[laravel::query]
pub struct PrivateMessageQuery {
    #[serde(alias = "MessageID", alias = "messageid")]
    pub message_id: Option<i64>,
    #[serde(alias = "RecipientID", alias = "recipientid")]
    pub recipient_id: Option<i64>,
    #[serde(alias = "ReplyTo", alias = "replyto")]
    pub reply_to: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct InboxDeleteForm {
    pub delete_ids: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PrivateMessageForm {
    #[validate(required, one_of("send", "delete"))]
    pub action: String,
    pub message_id: Option<i64>,
    pub recipient_id: Option<i64>,
    #[validate(max_length(200))]
    pub subject: Option<String>,
    #[validate(max_length(4000))]
    pub body: Option<String>,
}

#[derive(Serialize)]
struct InboxRow {
    id: i64,
    subject: String,
    sender_id: i64,
    sender_name: String,
    is_read: bool,
    date_sent: String,
}

pub async fn show_inbox(
    auth: Auth<User>,
    Query(query): Query<InboxQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Inbox.aspx").into_response());
    };

    let sort = match query.sort.as_deref() {
        Some("subject") => "subject",
        Some("author") => "author",
        _ => "date",
    };

    let base_filter = InboxMessage::recipient_id.eq(current_user.id) & InboxMessage::is_archived.eq(false);
    let total = InboxMessage::query().filter(base_filter.clone()).count().await?;
    let total_pages = total.div_ceil(INBOX_PAGE_SIZE).max(1);
    let page = query.page.unwrap_or(1).clamp(1, total_pages);
    let pages: Vec<u64> = (1..=total_pages).collect();

    let unread_messages = InboxMessage::query()
        .filter(base_filter.clone() & InboxMessage::is_read.eq(false))
        .count()
        .await?;

    let mut q = InboxMessage::query()
        .filter(base_filter)
        .with(InboxMessage::sender);
    q = match sort {
        "subject" => q.order_by(InboxMessage::subject.asc()),
        "author" => q.order_by(InboxMessage::sender_id.asc()),
        _ => q.order_by(InboxMessage::created_at.desc()),
    };

    let messages: Vec<InboxRow> = q
        .limit(INBOX_PAGE_SIZE)
        .offset((page - 1) * INBOX_PAGE_SIZE)
        .get()
        .await?
        .into_iter()
        .map(|m| InboxRow {
            id: m.id,
            subject: if m.subject.trim().is_empty() {
                "(no subject)".to_owned()
            } else {
                m.subject
            },
            sender_id: m.sender_id,
            sender_name: m.sender.username.clone(),
            is_read: m.is_read,
            date_sent: m.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
        })
        .collect();

    Ok(view(
        "my.inbox",
        data! {
            current_user,
            unread_messages,
            messages,
            page,
            total_pages,
            pages,
            sort,
        },
    )
    .into_response())
}

pub async fn delete_from_inbox(
    auth: Auth<User>,
    Valid(form): Valid<InboxDeleteForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Inbox.aspx").into_response());
    };

    if let Some(raw_ids) = form.delete_ids {
        for part in raw_ids.split(',') {
            if let Ok(msg_id) = part.trim().parse::<i64>()
                && let Some(mut msg) = InboxMessage::find(msg_id).await?
                && msg.recipient_id == current_user.id
            {
                update!(msg { is_archived: true, is_read: true }).await?;
            }
        }
    }

    Ok(Redirect::to("/My/Inbox.aspx").into_response())
}

pub async fn show_private_message(
    auth: Auth<User>,
    Query(query): Query<PrivateMessageQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Inbox.aspx").into_response());
    };

    if let Some(reply_id) = query.reply_to {
        let Some(orig) = InboxMessage::query()
            .filter(InboxMessage::id.eq(reply_id))
            .with((InboxMessage::sender, InboxMessage::recipient))
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        if orig.recipient_id != current_user.id && orig.sender_id != current_user.id {
            return Err(laravel::abort(403));
        }

        let (recipient_id, recipient_name) = if orig.sender_id == current_user.id {
            (orig.recipient_id, orig.recipient.username.clone())
        } else {
            (orig.sender_id, orig.sender.username.clone())
        };
        let orig_author = orig.sender.username.clone();
        let reply_subject = if orig.subject.to_ascii_lowercase().starts_with("re:") {
            orig.subject.clone()
        } else {
            format!("RE: {}", orig.subject)
        };
        let orig_date = orig.created_at.strftime("%-m/%-d/%Y at %-I:%M %p");
        let reply_body = format!(
            "\n\n------------------------------\nOn {orig_date} {orig_author} wrote:\n\n{}",
            orig.body
        );

        return Ok(view(
            "my.private_message",
            data! {
                current_user,
                mode => "compose",
                recipient_id,
                recipient_name,
                default_subject => reply_subject,
                default_body => reply_body,
            },
        )
        .into_response());
    }

    if let Some(msg_id) = query.message_id {
        let Some(mut msg) = InboxMessage::query()
            .filter(InboxMessage::id.eq(msg_id))
            .with(InboxMessage::sender)
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };

        if msg.recipient_id != current_user.id && msg.sender_id != current_user.id {
            return Err(laravel::abort(403));
        }

        if msg.recipient_id == current_user.id && !msg.is_read {
            let _ = update!(msg { is_read: true }).await;
        }

        let sender_id = msg.sender_id;
        let sender_name = msg.sender.username.clone();
        let date_sent = msg.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string();
        let subject = if msg.subject.trim().is_empty() {
            "(no subject)".to_owned()
        } else {
            msg.subject.clone()
        };
        let can_delete = msg.recipient_id == current_user.id;
        let pending_invitation_id = if msg.recipient_id == current_user.id
            && subject.eq_ignore_ascii_case("friend request")
        {
            Friendship::query()
                .filter(
                    Friendship::requester_id.eq(sender_id)
                        & Friendship::recipient_id.eq(current_user.id)
                        & Friendship::status.eq(FriendshipStatus::Pending),
                )
                .first()
                .await?
                .map(|f| f.id)
        } else {
            None
        };

        return Ok(view(
            "my.private_message",
            data! {
                current_user,
                mode => "read",
                message_id => msg.id,
                sender_id,
                sender_name,
                date_sent,
                subject,
                body => msg.body,
                can_delete,
                pending_invitation_id,
            },
        )
        .into_response());
    }

    let Some(recipient_id) = query.recipient_id else {
        return Ok(Redirect::to("/My/Inbox.aspx").into_response());
    };

    if recipient_id == current_user.id {
        return Ok(Redirect::to("/My/Inbox.aspx").into_response());
    }

    let Some(recipient) = User::find(recipient_id).await? else {
        return Err(laravel::abort(404));
    };

    Ok(view(
        "my.private_message",
        data! {
            current_user,
            mode => "compose",
            recipient_id => recipient.id,
            recipient_name => recipient.username,
            default_subject => "",
            default_body => "",
        },
    )
    .into_response())
}

pub async fn handle_private_message(
    auth: Auth<User>,
    Valid(form): Valid<PrivateMessageForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Inbox.aspx").into_response());
    };

    if form.action == "delete" {
        if let Some(msg_id) = form.message_id
            && let Some(mut msg) = InboxMessage::find(msg_id).await?
            && msg.recipient_id == current_user.id
        {
            update!(msg { is_archived: true, is_read: true }).await?;
        }
        return Ok(Redirect::to("/My/Inbox.aspx").into_response());
    }

    let Some(recipient_id) = form.recipient_id else {
        return Err(laravel::abort(400));
    };
    if recipient_id == current_user.id {
        return Err(laravel::abort(400));
    }
    let Some(recipient) = User::find(recipient_id).await? else {
        return Err(laravel::abort(404));
    };

    let subject = form.subject.unwrap_or_default().trim().to_owned();
    let body = form.body.unwrap_or_default().trim().to_owned();
    if body.is_empty() {
        invalid!("body" => "Please enter a message.");
    }

    create!(InboxMessage {
        sender_id: current_user.id,
        recipient_id: recipient.id,
        subject: if subject.is_empty() { "(no subject)".to_owned() } else { subject },
        body,
        is_read: false,
        is_archived: false,
        is_system: false,
    })
    .await?;

    let confirmation = format!("Your message has been sent to {}.", recipient.username);
    Ok(view(
        "my.private_message",
        data! {
            current_user,
            mode => "confirmed",
            confirmation,
        },
    )
    .into_response())
}
