use std::time::Duration;

use axum::body::Bytes;
use http::StatusCode;
use laravel::auth::Auth;
use laravel::http::Response;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::economy;
use crate::gameserver::{self, EnsureJobOutcome};
use crate::http::handlers::membership;
use crate::models::{
    AbuseReport, AbuseReportStatus, AbuseTargetType, ActiveJob, Asset, AssetType, Friendship,
    FriendshipStatus, JobStatus, StatEventType, User, UserAsset,
};
use crate::presence;
use crate::render::BodyColors;
use crate::tickets::{self, TicketPurpose};

const LAUNCH_TICKET_TTL: Duration = Duration::from_secs(300);
const UPLOAD_TICKET_TTL: Duration = Duration::from_secs(6 * 3600);

#[laravel::query]
pub struct BodyColorsQuery {
    #[serde(alias = "userId", alias = "UserID", alias = "userid", alias = "ID", alias = "id")]
    pub user_id: Option<i64>,
}

#[laravel::query]
pub struct ShirtGraphicQuery {
    #[serde(alias = "assetId", alias = "AssetID", alias = "assetid", alias = "ID", alias = "id")]
    pub asset_id: Option<i64>,
}

#[laravel::query]
pub struct GameServerQuery {
    #[serde(alias = "Key", alias = "token")]
    pub key: Option<String>,
}

#[laravel::query]
pub struct VisitQuery {
    #[serde(alias = "PlaceID", alias = "placeid", alias = "ID", alias = "id")]
    pub place_id: Option<i64>,
    #[serde(alias = "Upload")]
    pub upload: Option<i64>,
    #[serde(alias = "Ticket")]
    pub ticket: Option<String>,
}

#[laravel::query]
pub struct JoinQuery {
    #[serde(alias = "PlaceID", alias = "placeid", alias = "ID", alias = "id")]
    pub place_id: Option<i64>,
    #[serde(alias = "JobID", alias = "jobid")]
    pub job_id: Option<String>,
    #[serde(alias = "Ticket")]
    pub ticket: Option<String>,
}

#[laravel::query]
pub struct StatisticsQuery {
    #[serde(alias = "TypeID", alias = "typeid")]
    pub type_id: Option<i32>,
    #[serde(alias = "UserID", alias = "userid")]
    pub user_id: Option<i64>,
    #[serde(alias = "AssociatedUserID", alias = "associateduserid")]
    pub associated_user_id: Option<i64>,
    #[serde(alias = "AssociatedPlaceID", alias = "associatedplaceid")]
    pub associated_place_id: Option<i64>,
    #[serde(alias = "Key")]
    pub key: Option<String>,
}

#[laravel::query]
pub struct KeepAliveQuery {
    #[serde(alias = "UserID", alias = "userid")]
    pub user_id: Option<i64>,
    #[serde(alias = "PlaceID", alias = "placeid")]
    pub place_id: Option<i64>,
}

#[laravel::query]
pub struct ClientPresenceQuery {
    #[serde(alias = "UserID", alias = "userid")]
    pub user_id: Option<i64>,
    #[serde(alias = "PlaceID", alias = "placeid")]
    pub place_id: Option<i64>,
    #[serde(alias = "JobID", alias = "jobid")]
    pub job_id: Option<String>,
    #[serde(alias = "Action")]
    pub action: Option<String>,
    #[serde(alias = "Key")]
    pub key: Option<String>,
}

#[laravel::query]
pub struct PlaceLauncherQuery {
    #[serde(alias = "Request")]
    pub request: Option<String>,
    #[serde(alias = "placeId", alias = "PlaceID", alias = "placeid")]
    pub place_id: Option<i64>,
    #[serde(alias = "jobId", alias = "JobID", alias = "jobid")]
    pub job_id: Option<String>,
}

fn lua_long_string(value: &str) -> String {
    let cleaned = value.replace("]====]", "");
    format!("[====[{cleaned}]====]")
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

pub fn build_protocol_launch_url(mode: &str, place_id: i64, script_url: &str) -> String {
    let scheme = if mode.eq_ignore_ascii_case("edit") || mode.eq_ignore_ascii_case("ide") {
        "roblox-june2007-studio"
    } else {
        "roblox-june2007"
    };
    let launch_time_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!(
        "{scheme}:1+launchmode:{mode}+clientversion:2007+placelauncherurl:{}+launchtime:{launch_time_ms}+placeid:{place_id}",
        percent_encode_query_value(script_url)
    )
}

pub async fn build_character_appearance(user_id: i64, app_url: &str) -> laravel::Result<String> {
    let base = app_url.trim_end_matches('/');
    let mut urls = vec![format!("{base}/Asset/BodyColors.ashx?userId={user_id}")];

    let equipped = UserAsset::query()
        .filter(UserAsset::user_id.eq(user_id) & UserAsset::is_equipped.eq(true))
        .with(UserAsset::asset)
        .order_by(UserAsset::id.asc())
        .get()
        .await?;

    let mut has_shirt = false;
    for ua in equipped {
        if ua.asset.storage_path.is_none() {
            continue;
        }
        match ua.asset.asset_type {
            AssetType::Hat => {
                urls.push(format!("{base}/Data/Get.ashx?id={}", ua.asset_id));
            }
            AssetType::Tshirt if !has_shirt => {
                has_shirt = true;
                urls.push(format!("{base}/Asset/ShirtGraphic.ashx?assetId={}", ua.asset_id));
            }
            _ => {}
        }
    }

    Ok(urls.join(";"))
}

async fn is_accepted_friend(user_id: i64, creator_id: i64) -> laravel::Result<bool> {
    Friendship::query()
        .filter(
            Friendship::status.eq(FriendshipStatus::Accepted)
                & ((Friendship::requester_id.eq(user_id) & Friendship::recipient_id.eq(creator_id))
                    | (Friendship::requester_id.eq(creator_id)
                        & Friendship::recipient_id.eq(user_id))),
        )
        .exists()
        .await
}

async fn resolve_user_from_ticket_or_auth(
    auth: &Auth<User>,
    ticket_token: Option<&str>,
    purpose: TicketPurpose,
    expected_place_id: i64,
) -> laravel::Result<(Option<User>, Option<tickets::LaunchTicket>)> {
    if let Some(tok) = ticket_token
        && let Some(ticket) = tickets::peek(tok, purpose)
        && ticket.asset_id == expected_place_id
    {
        let user = User::find(ticket.user_id).await?;
        return Ok((user, Some(ticket)));
    }

    let user = auth.user().await?;
    Ok((user, None))
}

async fn is_user_moderated(user: &User) -> laravel::Result<bool> {
    if user.is_admin {
        return Ok(false);
    }
    Ok(membership::active_moderation_for_user(user.id).await?.is_some())
}

pub async fn body_colors(Query(query): Query<BodyColorsQuery>) -> laravel::Result<Response> {
    let colors = match query.user_id {
        Some(uid) => match User::find(uid).await? {
            Some(user) => BodyColors::from_json_str(&user.body_colors_json),
            None => BodyColors::default(),
        },
        None => BodyColors::default(),
    };

    let xml = format!(
        r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="http://www.roblox.com/roblox.xsd" version="4">
	<External>null</External>
	<External>nil</External>
	<Item class="BodyColors">
		<Properties>
			<int name="HeadColor">{}</int>
			<int name="LeftArmColor">{}</int>
			<int name="LeftLegColor">{}</int>
			<string name="Name">Body Colors</string>
			<int name="RightArmColor">{}</int>
			<int name="RightLegColor">{}</int>
			<int name="TorsoColor">{}</int>
			<bool name="archivable">true</bool>
		</Properties>
	</Item>
</roblox>"#,
        colors.head, colors.left_arm, colors.left_leg, colors.right_arm, colors.right_leg, colors.torso
    );

    Ok(Response::new(xml).with_header("content-type", "application/xml; charset=utf-8"))
}

pub async fn shirt_graphic(Query(query): Query<ShirtGraphicQuery>) -> laravel::Result<Response> {
    let Some(asset_id) = query.asset_id else {
        return Err(laravel::abort(404));
    };

    let Some(asset) = Asset::find(asset_id).await? else {
        return Err(laravel::abort(404));
    };

    if asset.asset_type != AssetType::Tshirt && asset.asset_type != AssetType::Decal {
        return Err(laravel::abort(404));
    }

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let xml = format!(
        r#"<roblox xmlns:xmime="http://www.w3.org/2005/05/xmlmime" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:noNamespaceSchemaLocation="http://www.roblox.com/roblox.xsd" version="4">
	<External>null</External>
	<External>nil</External>
	<Item class="ShirtGraphic">
		<Properties>
			<Content name="Graphic"><url>{app_url}/Data/Get.ashx?id={asset_id}</url></Content>
			<string name="Name">Shirt Graphic</string>
			<bool name="archivable">true</bool>
		</Properties>
	</Item>
</roblox>"#
    );

    Ok(Response::new(xml).with_header("content-type", "application/xml; charset=utf-8"))
}

pub async fn gameserver_script(Query(query): Query<GameServerQuery>) -> laravel::Result<Response> {
    let authorized = query
        .key
        .as_deref()
        .is_some_and(|k| tickets::constant_time_eq(k, tickets::gameserver_secret()));
    if !authorized {
        return Err(laravel::abort(403));
    }

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let lua = gameserver::build_gameserver_script(&app_url);
    Ok(Response::new(lua).with_header("content-type", "text/plain; charset=utf-8"))
}

pub async fn visit(auth: Auth<User>, Query(query): Query<VisitQuery>) -> laravel::Result<Response> {
    let Some(place_id) = query.place_id else {
        return Err(laravel::abort(404));
    };

    let Some(place) = Asset::query()
        .filter(Asset::id.eq(place_id) & Asset::asset_type.eq(AssetType::Place))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let (user_opt, _) =
        resolve_user_from_ticket_or_auth(&auth, query.ticket.as_deref(), TicketPurpose::Visit, place.id).await?;
    let Some(mut user) = user_opt else {
        return Err(laravel::abort(403));
    };
    if is_user_moderated(&user).await? {
        return Err(laravel::abort(403));
    }

    let is_owner = user.id == place.creator_id;
    let is_friend = if !is_owner && !place.is_public {
        is_accepted_friend(user.id, place.creator_id).await?
    } else {
        false
    };
    if !is_owner && !((place.is_public || is_friend) && place.allow_copying) {
        return Err(laravel::abort(403));
    }

    presence::set_in_game(user.id, place.id, &place.name, place.is_public, None);
    let _ = update!(user {
        last_seen_at: Some(laravel::now().timestamp()),
    })
    .await;

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let appearance = build_character_appearance(user.id, &app_url).await?;
    let under13 = if user.age_group == "under13" { "true" } else { "false" };
    let supersafe = if user.chat_mode == "supersafe" { "true" } else { "false" };

    let asset_url = if is_owner {
        let asset_ticket = query.ticket.clone().unwrap_or_else(|| {
            tickets::issue(user.id, place.id, TicketPurpose::Visit, None, LAUNCH_TICKET_TTL)
        });
        format!("{app_url}/Data/Get.ashx?id={}&ticket={asset_ticket}", place.id)
    } else {
        format!("{app_url}/Data/Get.ashx?id={}", place.id)
    };

    let upload_url = if is_owner && query.upload.unwrap_or(place.id) == place.id {
        let upload_ticket =
            tickets::issue(user.id, place.id, TicketPurpose::Upload, None, UPLOAD_TICKET_TTL);
        format!("{app_url}/Data/Upload.ashx?assetid={}&ticket={upload_ticket}", place.id)
    } else {
        String::new()
    };

    let player_name = lua_long_string(&user.username);
    let ping_url = format!("{app_url}/Game/KeepAlivePinger.ashx?UserID={}&PlaceID={}", user.id, place.id);
    let stat_url = format!(
        "{app_url}/Game/Statistics.ashx?TypeID=4&UserID={}&AssociatedUserID={}&AssociatedPlaceID={}",
        user.id, place.creator_id, place.id
    );
    let err_url = format!("{app_url}/Error/Lua.ashx?PlaceID={}", place.id);

    let lua = format!(
        r#"visit = game:GetService("Visit")

local message = Instance.new("Message")
message.Parent = workspace

workspace:SetPhysicsThrottleEnabled(true)

function characterRessurection(player)
	if player.Character then
		local humanoid = player.Character:FindFirstChild("Humanoid")
		if humanoid then
			humanoid.Died:connect(function() wait(5) player:LoadCharacter() end)
		end
	end
end
game:GetService("Players").PlayerAdded:connect(function(player)
	characterRessurection(player)
	player.Changed:connect(function(name)
		if name=="Character" then
			characterRessurection(player)
		end
	end)
end)

function doVisit()
	message.Text = "Loading Game"
	game:Load("{asset_url}")
	visit:SetUploadUrl("{upload_url}")

	message.Text = "Running"
	game:GetService("RunService"):Run()

	message.Text = "Creating Player"
	player = game:GetService("Players"):CreateLocalPlayer({user_id})
	player.Name = {player_name}
	player.CharacterAppearance = "{appearance}"
	player:LoadCharacter()

	message.Text = "Setting GUI"
	player:SetUnder13({under13})
	player:SetSuperSafeChat({supersafe})

	message.Text = "Setting Ping"
	visit:SetPing("{ping_url}", 30)
	pcall(function()
		game:HttpGet("{ping_url}")
	end)

	message.Text = "Sending Stats"
	pcall(function()
		game:HttpGet("{stat_url}")
	end)
end

success, err = pcall(doVisit)

if success then
	message.Parent = nil
else
	print(err)
	visit:SetUploadUrl("")
	wait(5)
	message.Text = "Error on visit: " .. tostring(err)
	pcall(function()
		game:HttpPost("{err_url}", "Visit.lua: " .. tostring(err))
	end)
end
"#,
        user_id = user.id,
    );

    Ok(Response::new(lua).with_header("content-type", "text/plain; charset=utf-8"))
}

pub async fn edit(auth: Auth<User>, Query(query): Query<VisitQuery>) -> laravel::Result<Response> {
    let Some(place_id) = query.place_id else {
        return Err(laravel::abort(404));
    };

    let Some(place) = Asset::query()
        .filter(Asset::id.eq(place_id) & Asset::asset_type.eq(AssetType::Place))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let (user_opt, _) =
        resolve_user_from_ticket_or_auth(&auth, query.ticket.as_deref(), TicketPurpose::Edit, place.id).await?;
    let Some(user) = user_opt else {
        return Err(laravel::abort(403));
    };
    if is_user_moderated(&user).await? {
        return Err(laravel::abort(403));
    }

    if user.id != place.creator_id {
        return Err(laravel::abort(403));
    }

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let asset_ticket = query.ticket.clone().unwrap_or_else(|| {
        tickets::issue(user.id, place.id, TicketPurpose::Edit, None, LAUNCH_TICKET_TTL)
    });
    let upload_ticket =
        tickets::issue(user.id, place.id, TicketPurpose::Upload, None, UPLOAD_TICKET_TTL);

    let asset_url = format!("{app_url}/Data/Get.ashx?id={}&ticket={asset_ticket}", place.id);
    let upload_url = format!("{app_url}/Data/Upload.ashx?assetid={}&ticket={upload_ticket}", place.id);
    let err_url = format!("{app_url}/Error/Lua.ashx?PlaceID={}", place.id);

    let lua = format!(
        r#"visit = game:GetService("Visit")

local message = Instance.new("Message")
message.Parent = workspace

function doEdit()
	message.Text = "Loading Place"
	game:Load("{asset_url}")
	visit:SetUploadUrl("{upload_url}")
end

success, err = pcall(doEdit)

if success then
	message.Parent = nil
else
	print(err)
	visit:SetUploadUrl("")
	wait(5)
	message.Text = "Error loading place: " .. tostring(err)
	pcall(function()
		game:HttpPost("{err_url}", "Edit.lua: " .. tostring(err))
	end)
end
"#
    );

    Ok(Response::new(lua).with_header("content-type", "text/plain; charset=utf-8"))
}

pub async fn join(auth: Auth<User>, Query(query): Query<JoinQuery>) -> laravel::Result<Response> {
    let Some(place_id) = query.place_id else {
        return Err(laravel::abort(404));
    };

    let Some(place) = Asset::query()
        .filter(Asset::id.eq(place_id) & Asset::asset_type.eq(AssetType::Place))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let (user_opt, ticket_opt) =
        resolve_user_from_ticket_or_auth(&auth, query.ticket.as_deref(), TicketPurpose::Join, place.id).await?;
    let Some(mut user) = user_opt else {
        return Err(laravel::abort(403));
    };
    if is_user_moderated(&user).await? {
        return Err(laravel::abort(403));
    }

    let is_owner = user.id == place.creator_id;
    let is_friend = if !is_owner && !place.is_public {
        is_accepted_friend(user.id, place.creator_id).await?
    } else {
        false
    };

    if !place.is_public && !is_owner && !user.is_admin && !is_friend {
        return Err(laravel::abort(403));
    }

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let requested_job = query
        .job_id
        .as_deref()
        .or_else(|| ticket_opt.as_ref().and_then(|t| t.job_id.as_deref()));

    let job = if let Some(job_id) = requested_job {
        match ActiveJob::query()
            .filter(
                ActiveJob::job_id.eq(job_id)
                    & ActiveJob::place_id.eq(place.id)
                    & ActiveJob::status.eq(JobStatus::Running),
            )
            .first()
            .await?
        {
            Some(job) => job,
            None => match gameserver::ensure_job(&place, None, &app_url).await? {
                EnsureJobOutcome::Ready(job) => *job,
                _ => return Err(laravel::abort(503)),
            },
        }
    } else {
        match gameserver::ensure_job(&place, None, &app_url).await? {
            EnsureJobOutcome::Ready(job) => *job,
            _ => return Err(laravel::abort(503)),
        }
    };

    let appearance = build_character_appearance(user.id, &app_url).await?;
    presence::set_in_game(
        user.id,
        place.id,
        &place.name,
        place.is_public,
        Some(job.job_id.clone()),
    );
    let _ = update!(user {
        last_seen_at: Some(laravel::now().timestamp()),
    })
    .await;
    let under13 = if user.age_group == "under13" { "true" } else { "false" };
    let supersafe = if user.chat_mode == "supersafe" { "true" } else { "false" };
    let player_name = lua_long_string(&user.username);
    let ping_url = format!("{app_url}/Game/KeepAlivePinger.ashx?UserID={}&PlaceID={}", user.id, place.id);
    let stat_url = format!(
        "{app_url}/Game/Statistics.ashx?TypeID=4&UserID={}&AssociatedUserID={}&AssociatedPlaceID={}",
        user.id, place.creator_id, place.id
    );

    let lua = format!(
        r#"local server = "{host}"
local serverport = {port}
local clientport = 0
local playername = {player_name}
local userId = {user_id}

game:SetMessage("Connecting to Server")

local client = game:service("NetworkClient")
local visit = game:service("Visit")

function setMessage(message)
	game:SetMessage(message)
end

function dieerror(errmsg)
	game:SetMessage(errmsg)
	wait(math.huge)
end

function onDisconnection(peer, lostConnection)
	if lostConnection then
		setMessage("You have lost the connection to the game")
	else
		setMessage("This game has shut down")
	end
end

function onConnectionAccepted(url, replicator)
	local waitingForMarker = true
	local success, err = pcall(function()
		replicator.Disconnection:connect(onDisconnection)
		local marker = replicator:SendMarker()
		marker.Received:connect(function()
			waitingForMarker = false
			game:SetMessage("Requesting character")
			replicator:RequestCharacter()
			game:SetMessage("Waiting for character")
			while not player.Character do
				wait()
			end
			game:ClearMessage()
		end)
	end)
	if not success then
		dieerror(tostring(err))
		return
	end
	while waitingForMarker do
		workspace:ZoomToExtents()
		wait(0.5)
	end
end

function onConnectionFailed(_, error)
	setMessage("Failed to connect to the Game. (ID=" .. tostring(error) .. ")")
end

function onConnectionRejected()
	setMessage("This game is not available. Please try another")
end

client.ConnectionAccepted:connect(onConnectionAccepted)
client.ConnectionRejected:connect(onConnectionRejected)
client.ConnectionFailed:connect(onConnectionFailed)

local success, err = pcall(function()
	game:SetMessage("Creating Player")
	player = game:service("Players"):CreateLocalPlayer(userId)
	player.Name = playername
	player.CharacterAppearance = "{appearance}"
	player:SetUnder13({under13})
	player:SetSuperSafeChat({supersafe})
	visit:SetPing("{ping_url}", 30)
	pcall(function()
		game:HttpGet("{ping_url}")
	end)
	pcall(function()
		game:HttpGet("{stat_url}")
	end)
	game:SetMessage("Connecting to Server")
	client:Connect(server, serverport, clientport, 20)
end)

if not success then
	dieerror(tostring(err))
end
"#,
        host = job.host_address,
        port = job.port,
        user_id = user.id,
    );

    Ok(Response::new(lua).with_header("content-type", "text/plain; charset=utf-8"))
}

pub async fn statistics(Query(query): Query<StatisticsQuery>) -> laravel::Result<Response> {
    let Some(type_id) = query.type_id else {
        return Ok(Response::new("OK").with_header("content-type", "text/plain"));
    };

    match type_id {
        4 => {
            if let Some(place_id) = query.associated_place_id
                && let Some(mut place) = Asset::query()
                    .filter(Asset::id.eq(place_id) & Asset::asset_type.eq(AssetType::Place))
                    .first()
                    .await?
            {
                let next_visits = place.visits.saturating_add(1);
                let creator_id = place.creator_id;
                let updated_at = place.updated_at;
                update!(place { visits: next_visits, updated_at }).await?;
                let _ = economy::award_place_visit(&place, query.user_id).await;
                if let Some(creator) = User::find(creator_id).await? {
                    let _ = crate::badges::sync_user_badges(&creator).await;
                }
            }
        }
        15 => {
            let authorized = query
                .key
                .as_deref()
                .is_some_and(|k| tickets::constant_time_eq(k, tickets::gameserver_secret()));
            if !authorized {
                return Err(laravel::abort(403));
            }
            if let Some(uid) = query.user_id
                && uid > 0
                && query.associated_user_id != Some(uid)
                && let Some(mut user) = User::find(uid).await?
            {
                let next_ko = user.knockouts.saturating_add(1);
                update!(user { knockouts: next_ko }).await?;
                let _ = economy::record_stat_event(
                    StatEventType::Knockout,
                    uid,
                    query.associated_place_id,
                )
                .await;
                let _ = crate::badges::sync_user_badges(&user).await;
            }
        }
        16 => {
            let authorized = query
                .key
                .as_deref()
                .is_some_and(|k| tickets::constant_time_eq(k, tickets::gameserver_secret()));
            if !authorized {
                return Err(laravel::abort(403));
            }
            if let Some(uid) = query.user_id
                && uid > 0
                && let Some(mut user) = User::find(uid).await?
            {
                let next_wo = user.wipeouts.saturating_add(1);
                update!(user { wipeouts: next_wo }).await?;
                let _ = economy::record_stat_event(
                    StatEventType::Wipeout,
                    uid,
                    query.associated_place_id,
                )
                .await;
                let _ = crate::badges::sync_user_badges(&user).await;
            }
        }
        _ => {}
    }

    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

pub async fn place_launcher(
    auth: Auth<User>,
    Query(query): Query<PlaceLauncherQuery>,
) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(Response::new(json!({ "status": 4, "message": "Login required" }).to_string())
            .with_status(StatusCode::UNAUTHORIZED)
            .with_header("content-type", "application/json"));
    };
    if is_user_moderated(&user).await? {
        return Ok(Response::new(json!({ "status": 4, "message": "Access denied" }).to_string())
            .with_status(StatusCode::FORBIDDEN)
            .with_header("content-type", "application/json"));
    }

    let Some(place_id) = query.place_id else {
        return Ok(Response::new(json!({ "status": 4, "message": "Missing placeId" }).to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .with_header("content-type", "application/json"));
    };

    let Some(place) = Asset::query()
        .filter(Asset::id.eq(place_id) & Asset::asset_type.eq(AssetType::Place))
        .first()
        .await?
    else {
        return Ok(Response::new(json!({ "status": 4, "message": "Place not found" }).to_string())
            .with_status(StatusCode::NOT_FOUND)
            .with_header("content-type", "application/json"));
    };

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let request_kind = query.request.as_deref().unwrap_or("RequestGame");
    let is_owner = user.id == place.creator_id;

    if request_kind.eq_ignore_ascii_case("RequestSolo") {
        let is_friend = if !is_owner && !place.is_public {
            is_accepted_friend(user.id, place.creator_id).await?
        } else {
            false
        };
        if !is_owner && !((place.is_public || is_friend) && place.allow_copying) {
            return Ok(Response::new(json!({ "status": 4, "message": "Access denied" }).to_string())
                .with_status(StatusCode::FORBIDDEN)
                .with_header("content-type", "application/json"));
        }
        let ticket = tickets::issue(user.id, place.id, TicketPurpose::Visit, None, LAUNCH_TICKET_TTL);
        let script_url = if is_owner {
            format!("{app_url}/Game/visit.ashx?PlaceID={}&upload={}&Ticket={ticket}", place.id, place.id)
        } else {
            format!("{app_url}/Game/visit.ashx?PlaceID={}&Ticket={ticket}", place.id)
        };
        let launch_url = build_protocol_launch_url("play", place.id, &script_url);
        return Ok(Response::new(
            json!({
                "status": 2,
                "joinScriptUrl": script_url,
                "authenticationUrl": format!("{app_url}/Login/Negotiate.ashx"),
                "launchUrl": launch_url,
            })
            .to_string(),
        )
        .with_header("content-type", "application/json"));
    }

    if request_kind.eq_ignore_ascii_case("RequestEdit") {
        if !is_owner {
            return Ok(Response::new(json!({ "status": 4, "message": "Access denied" }).to_string())
                .with_status(StatusCode::FORBIDDEN)
                .with_header("content-type", "application/json"));
        }
        let ticket = tickets::issue(user.id, place.id, TicketPurpose::Edit, None, LAUNCH_TICKET_TTL);
        let script_url =
            format!("{app_url}/Game/edit.ashx?PlaceID={}&upload={}&Ticket={ticket}", place.id, place.id);
        let launch_url = build_protocol_launch_url("edit", place.id, &script_url);
        return Ok(Response::new(
            json!({
                "status": 2,
                "joinScriptUrl": script_url,
                "authenticationUrl": format!("{app_url}/Login/Negotiate.ashx"),
                "launchUrl": launch_url,
            })
            .to_string(),
        )
        .with_header("content-type", "application/json"));
    }

    let is_friend = if !is_owner && !place.is_public {
        is_accepted_friend(user.id, place.creator_id).await?
    } else {
        false
    };
    if !place.is_public && !is_owner && !user.is_admin && !is_friend {
        return Ok(Response::new(json!({ "status": 4, "message": "Access denied" }).to_string())
            .with_status(StatusCode::FORBIDDEN)
            .with_header("content-type", "application/json"));
    }

    let target_job = if request_kind.eq_ignore_ascii_case("RequestGameJob") {
        query.job_id.as_deref()
    } else {
        None
    };

    match gameserver::ensure_job(&place, target_job, &app_url).await? {
        EnsureJobOutcome::Ready(job) => {
            let ticket = tickets::issue(
                user.id,
                place.id,
                TicketPurpose::Join,
                Some(job.job_id.clone()),
                LAUNCH_TICKET_TTL,
            );
            let script_url = format!(
                "{app_url}/Game/join.ashx?PlaceID={}&JobID={}&Ticket={ticket}",
                place.id, job.job_id
            );
            let launch_url = build_protocol_launch_url("play", place.id, &script_url);
            Ok(Response::new(
                json!({
                    "status": 2,
                    "jobId": job.job_id,
                    "joinScriptUrl": script_url,
                    "authenticationUrl": format!("{app_url}/Login/Negotiate.ashx"),
                    "launchUrl": launch_url,
                })
                .to_string(),
            )
            .with_header("content-type", "application/json"))
        }
        EnsureJobOutcome::GameFull => Ok(Response::new(
            json!({ "status": 6, "message": "The game you requested is full." }).to_string(),
        )
        .with_header("content-type", "application/json")),
        EnsureJobOutcome::GameEnded => Ok(Response::new(
            json!({ "status": 5, "message": "The game you requested has ended." }).to_string(),
        )
        .with_header("content-type", "application/json")),
        EnsureJobOutcome::NoServersAvailable => Ok(Response::new(
            json!({ "status": 3, "message": "There are no game servers available at this time." }).to_string(),
        )
        .with_header("content-type", "application/json")),
        EnsureJobOutcome::Error(err) => Ok(Response::new(
            json!({ "status": 4, "message": err }).to_string(),
        )
        .with_header("content-type", "application/json")),
    }
}

pub async fn help() -> laravel::Result<laravel::view::View> {
    Ok(view("game.help", data! {}))
}

pub async fn keep_alive(Query(query): Query<KeepAliveQuery>) -> laravel::Result<Response> {
    if let Some(uid) = query.user_id
        && uid > 0
    {
        if let Some(mut user) = User::find(uid).await? {
            if is_user_moderated(&user).await? {
                presence::clear_in_game(uid, None);
                return Ok(Response::new("8").with_header("content-type", "text/plain"));
            }
            let _ = update!(user {
                last_seen_at: Some(laravel::now().timestamp()),
            })
            .await;
        }
        if let Some(place_id) = query.place_id
            && let Some(place) = Asset::find(place_id).await?
        {
            presence::touch_in_game(uid, place.id, &place.name, place.is_public);
        }
    }
    Ok(Response::new("8").with_header("content-type", "text/plain"))
}

pub async fn client_presence(Query(query): Query<ClientPresenceQuery>) -> laravel::Result<Response> {
    let authorized = query
        .key
        .as_deref()
        .is_some_and(|k| tickets::constant_time_eq(k, tickets::gameserver_secret()));
    if !authorized {
        return Ok(Response::new("OK").with_header("content-type", "text/plain"));
    }

    if let Some(uid) = query.user_id
        && uid > 0
    {
        if query
            .action
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case("leave"))
        {
            presence::clear_in_game(uid, query.place_id);
        } else {
            if let Some(mut user) = User::find(uid).await? {
                if is_user_moderated(&user).await? {
                    tickets::revoke_user(uid);
                    presence::clear_in_game(uid, None);
                    return Ok(Response::new("KICK").with_header("content-type", "text/plain"));
                }
                let _ = update!(user {
                    last_seen_at: Some(laravel::now().timestamp()),
                })
                .await;
            }
            if let Some(place_id) = query.place_id
                && let Some(place) = Asset::find(place_id).await?
            {
                presence::set_in_game(uid, place.id, &place.name, place.is_public, query.job_id.clone());
            }
        }
    }

    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

pub async fn negotiate() -> laravel::Result<Response> {
    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

#[laravel::query]
pub struct ErrorDmpQuery {
    #[serde(alias = "FileName", alias = "fileName")]
    pub filename: Option<String>,
}

fn extract_report_user_id(xml: &str) -> Option<i64> {
    let tag_start = xml.find("<report")?;
    let rest = &xml[tag_start..];
    let tag_end = rest.find('>')?;
    let header = &rest[..tag_end];
    let attr_pos = header.find("userID=")?;
    let after = &header[attr_pos + "userID=".len()..];
    let quote = after.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let val_start = &after[1..];
    let end = val_start.find(quote as char)?;
    let uid = val_start[..end].trim().parse::<i64>().ok()?;
    (uid > 0).then_some(uid)
}

pub async fn abuse_report(body: String) -> laravel::Result<Response> {
    tracing::warn!(payload = %body, "in-game abuse report received");
    let reporter_id = extract_report_user_id(&body);
    let comment: String = body.chars().take(4000).collect();
    let _ = create!(AbuseReport {
        reporter_id,
        target_type: AbuseTargetType::InGameChat,
        target_id: None::<i64>,
        target_user_id: None::<i64>,
        category: "In-Game Chat",
        comment,
        return_url: "",
        status: AbuseReportStatus::Open,
        resolved_by: None::<i64>,
    })
    .await;
    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

pub async fn lua_error(body: String) -> laravel::Result<Response> {
    tracing::warn!(payload = %body, "client lua error reported");
    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

pub async fn error_report_dialog() -> laravel::Result<laravel::view::View> {
    Ok(view("error.report_dialog", data! {}))
}

pub async fn error_dmp(
    Query(query): Query<ErrorDmpQuery>,
    body: Bytes,
) -> laravel::Result<Response> {
    tracing::warn!(
        filename = query.filename.as_deref().unwrap_or(""),
        bytes = body.len(),
        "client crash dump received"
    );
    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}

pub async fn machine_configuration(body: String) -> laravel::Result<Response> {
    let preview: String = body.chars().take(1024).collect();
    tracing::debug!(payload = %preview, "client machine configuration received");
    Ok(Response::new("OK").with_header("content-type", "text/plain"))
}
