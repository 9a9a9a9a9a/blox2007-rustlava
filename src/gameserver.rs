use std::collections::{HashMap, HashSet};
use std::net::UdpSocket;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use laravel::model::{create, update};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::models::{ActiveJob, Asset, JobStatus, ModerationAction, User};
use crate::presence;
use crate::tickets;

const PORT_START: i32 = 53640;
const PORT_END: i32 = 53700;
const JOB_LEASE_SECS: f64 = 300.0;
const EMPTY_SHUTDOWN_SECS: u64 = 90;
const STALE_STARTING_SECS: i64 = 45;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub enum EnsureJobOutcome {
    Ready(Box<ActiveJob>),
    GameFull,
    GameEnded,
    NoServersAvailable,
    Error(String),
}

#[derive(Serialize)]
struct OpenJobRequest<'a> {
    timeout: f64,
    script: ScriptPayload<'a>,
}

#[derive(Serialize)]
struct ExecuteRequest<'a> {
    script: ScriptPayload<'a>,
}

#[derive(Serialize)]
struct TouchRequest {
    timeout: f64,
}

#[derive(Serialize)]
struct ScriptPayload<'a> {
    name: &'a str,
    script: &'a str,
    arguments: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct ExecuteResponse {
    result: Vec<serde_json::Value>,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("build gameserver http client")
    })
}

fn allocation_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn empty_since_map() -> &'static Mutex<HashMap<String, Instant>> {
    static MAP: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn service_url() -> String {
    std::env::var("GAMESERVER_SERVICE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:64989".to_owned())
}

pub fn public_host() -> String {
    if let Ok(host) = std::env::var("GAMESERVER_PUBLIC_HOST") {
        let trimmed = host.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    let cfg = laravel::config();
    let app_url = cfg.app.url.trim();
    let without_scheme = app_url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(app_url);
    let authority = without_scheme.split('/').next().unwrap_or("127.0.0.1");
    if let Some((host, _)) = authority.rsplit_once(':')
        && !host.is_empty()
    {
        return host.to_owned();
    }
    authority.to_owned()
}

pub fn build_gameserver_script(app_url: &str) -> String {
    let base = app_url.trim_end_matches('/');
    let key = tickets::gameserver_secret();

    format!(
        r#"local placeId, port, sleeptime, throttleEnabled, jobId = ...

if port==nil then
	port = 53640
end
if sleeptime==nil then
	sleeptime = 20
end
if throttleEnabled==nil then
	throttleEnabled = true
end

workspace:SetPhysicsThrottleEnabled(throttleEnabled)

local ns = game:service("NetworkServer")

game:service("Players"):SetAbuseReportUrl("{base}/AbuseReport/InGameChatHandler.ashx")

function waitForChild(parent, childName)
	while true do
		local child = parent:findFirstChild(childName)
		if child then
			return child
		end
		parent.ChildAdded:wait()
	end
end

function getKillerOfHumanoidIfStillInGame(humanoid)
	local tag = humanoid:findFirstChild("creator")
	if tag then
		local killer = tag.Value
		if killer and killer.Parent then
			return killer
		end
	end
	return nil
end

function onDied(victim, humanoid)
	local killer = getKillerOfHumanoidIfStillInGame(humanoid)
	local victorId = 0
	if killer then
		victorId = killer.userId
		print("STAT: kill by " .. victorId .. " of " .. victim.userId)
		if placeId~=nil then
			pcall(function()
				game:httpGet("{base}/Game/Statistics.ashx?TypeID=15&UserID=" .. victorId .. "&AssociatedUserID=" .. victim.userId .. "&AssociatedPlaceID=" .. placeId .. "&key={key}")
			end)
		end
	end
	print("STAT: death of " .. victim.userId .. " by " .. victorId)
	if placeId~=nil then
		pcall(function()
			game:httpGet("{base}/Game/Statistics.ashx?TypeID=16&UserID=" .. victim.userId .. "&AssociatedUserID=" .. victorId .. "&AssociatedPlaceID=" .. placeId .. "&key={key}")
		end)
	end
end

function createDeathMonitor(player)
	if player.Character then
		local humanoid = waitForChild(player.Character, "Humanoid")
		humanoid.Died:connect(function()
			onDied(player, humanoid)
		end)
	end
end

game:service("Players").ChildAdded:connect(function(player)
	createDeathMonitor(player)
	player.Changed:connect(function(property)
		if property=="Character" then
			createDeathMonitor(player)
		end
	end)
end)

function characterRessurection(player)
	if player.Character then
		local humanoid = player.Character:findFirstChild("Humanoid")
		if humanoid then
			humanoid.Died:connect(function() wait(5) player:LoadCharacter() end)
		end
	end
end

game:service("Players").PlayerAdded:connect(function(player)
	print("Player " .. player.userId .. " added")
	if placeId~=nil and player.userId>0 then
		local url = "{base}/Game/ClientPresence.ashx?UserID=" .. player.userId .. "&PlaceID=" .. placeId .. "&Action=join&key={key}"
		if jobId~=nil then
			url = url .. "&JobID=" .. tostring(jobId)
		end
		local ok, res = pcall(function()
			return game:httpGet(url)
		end)
		if ok and res == "KICK" then
			local targetId = player.userId
			local function closeMatching()
				local closed = false
				local children = ns:GetChildren()
				for i = 1, #children do
					local rep = children[i]
					local rok, p = pcall(function() return rep:GetPlayer() end)
					if rok and p and p.userId == targetId then
						pcall(function() rep:CloseConnection() end)
						closed = true
					end
				end
				return closed
			end
			if not closeMatching() then
				wait(0.5)
				closeMatching()
			end
			pcall(function() player.Parent = nil end)
			return
		end
	end
	characterRessurection(player)
	player.Changed:connect(function(name)
		if name=="Character" then
			characterRessurection(player)
		end
	end)
end)

game:service("Players").ChildRemoved:connect(function(player)
	pcall(function()
		if placeId~=nil and player and player.userId and player.userId>0 then
			game:httpGet("{base}/Game/ClientPresence.ashx?UserID=" .. player.userId .. "&PlaceID=" .. placeId .. "&Action=leave&key={key}")
		end
	end)
end)

if port>0 then
	if placeId~=nil then
		game:load("{base}/Data/Get.ashx?id=" .. placeId .. "&internal_token={key}")
	end
	ns:start(port, sleeptime)
end

game:service("RunService"):run()
"#
    )
}

async fn touch_job(job_id: &str) -> Result<(), String> {
    let endpoint = format!("{}/jobs/{job_id}/touch", service_url());
    let resp = http_client()
        .post(&endpoint)
        .timeout(PROBE_TIMEOUT)
        .json(&TouchRequest {
            timeout: JOB_LEASE_SECS,
        })
        .send()
        .await
        .map_err(|e| format!("gameserver touch failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("gameserver touch returned {status}: {body}"));
    }

    Ok(())
}

async fn close_job(job_id: &str) {
    let endpoint = format!("{}/jobs/{job_id}", service_url());
    let _ = http_client().delete(&endpoint).timeout(PROBE_TIMEOUT).send().await;
}

async fn query_client_state(job_id: &str) -> Result<(i32, Vec<i64>), String> {
    let endpoint = format!("{}/jobs/{job_id}/execute", service_url());
    let payload = ExecuteRequest {
        script: ScriptPayload {
            name: "PollClientCount",
            script: r#"local ns = game:findFirstChild("NetworkServer")
local count = 0
if ns then count = ns:GetClientCount() end
local ids = ""
local players = game:findFirstChild("Players")
if players then
	local list = players:GetChildren()
	for i = 1, #list do
		local p = list[i]
		if p and p.userId and p.userId > 0 then
			if ids ~= "" then ids = ids .. "," end
			ids = ids .. tostring(p.userId)
		end
	end
end
return count, ids"#,
            arguments: Vec::new(),
        },
    };

    let resp = http_client()
        .post(&endpoint)
        .timeout(PROBE_TIMEOUT)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("gameserver poll failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("gameserver poll returned {status}: {body}"));
    }

    let parsed: ExecuteResponse = resp
        .json()
        .await
        .map_err(|e| format!("invalid gameserver poll json: {e}"))?;

    let count = parsed
        .result
        .first()
        .and_then(|v| v.as_f64().or_else(|| v.as_i64().map(|n| n as f64)))
        .map(|n| n.round() as i32)
        .unwrap_or(0);

    let player_ids: Vec<i64> = parsed
        .result
        .get(1)
        .and_then(|v| v.as_str())
        .map(|csv| {
            csv.split(',')
                .filter_map(|part| part.trim().parse::<i64>().ok())
                .filter(|&id| id > 0)
                .collect()
        })
        .unwrap_or_default();

    Ok((count.max(0), player_ids))
}

async fn kick_players_from_job(job_id: &str, user_ids: &[i64]) -> Result<i32, String> {
    let csv = user_ids
        .iter()
        .copied()
        .filter(|&id| id > 0)
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(",");
    if csv.is_empty() {
        return Ok(0);
    }

    let endpoint = format!("{}/jobs/{job_id}/execute", service_url());
    let payload = ExecuteRequest {
        script: ScriptPayload {
            name: "KickPlayers",
            script: r#"local csv = ...
local targetSet = {}
for idStr in string.gmatch(tostring(csv or ""), "%d+") do
	local id = tonumber(idStr)
	if id and id > 0 then
		targetSet[id] = true
	end
end
local kicked = 0
local ns = game:findFirstChild("NetworkServer")
if ns then
	local children = ns:GetChildren()
	for i = 1, #children do
		local rep = children[i]
		local ok, p = pcall(function() return rep:GetPlayer() end)
		if ok and p and p.userId and targetSet[p.userId] then
			pcall(function() rep:CloseConnection() end)
			kicked = kicked + 1
		end
	end
end
local players = game:findFirstChild("Players")
if players then
	local list = players:GetChildren()
	for i = 1, #list do
		local p = list[i]
		if p and p.userId and targetSet[p.userId] then
			pcall(function() p.Parent = nil end)
			kicked = kicked + 1
		end
	end
end
return kicked"#,
            arguments: vec![serde_json::json!(csv)],
        },
    };

    let resp = http_client()
        .post(&endpoint)
        .timeout(PROBE_TIMEOUT)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("gameserver kick failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("gameserver kick returned {status}: {body}"));
    }

    let parsed: ExecuteResponse = resp
        .json()
        .await
        .map_err(|e| format!("invalid gameserver kick json: {e}"))?;

    let kicked = parsed
        .result
        .first()
        .and_then(|v| v.as_f64().or_else(|| v.as_i64().map(|n| n as f64)))
        .map(|n| n.round() as i32)
        .unwrap_or(0);

    Ok(kicked.max(0))
}

pub async fn kick_user_from_all_jobs(user_id: i64) {
    if user_id <= 0 {
        return;
    }

    tickets::revoke_user(user_id);
    presence::clear_in_game(user_id, None);

    let Ok(jobs) = ActiveJob::query()
        .filter(ActiveJob::status.eq(JobStatus::Running) | ActiveJob::status.eq(JobStatus::Starting))
        .get()
        .await
    else {
        return;
    };

    let mut set = JoinSet::new();
    for job in jobs {
        let job_id = job.job_id;
        set.spawn(async move {
            if let Err(err) = kick_players_from_job(&job_id, &[user_id]).await {
                tracing::warn!(%err, %job_id, user_id, "failed to kick moderated user from job");
            }
        });
    }

    while set.join_next().await.is_some() {}
}

async fn open_job(job_id: &str, place_id: i64, port: i32, app_url: &str) -> Result<(), String> {
    let endpoint = format!("{}/jobs/{job_id}", service_url());
    let script = build_gameserver_script(app_url);
    let payload = OpenJobRequest {
        timeout: JOB_LEASE_SECS,
        script: ScriptPayload {
            name: "GameServer",
            script: &script,
            arguments: vec![
                serde_json::json!(place_id),
                serde_json::json!(port),
                serde_json::json!(20),
                serde_json::json!(true),
                serde_json::json!(job_id),
            ],
        },
    };

    let resp = http_client()
        .put(&endpoint)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("gameserver open failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("gameserver open returned {status}: {body}"));
    }

    Ok(())
}

async fn allocate_port() -> laravel::Result<Option<i32>> {
    let used: HashSet<i32> = ActiveJob::query()
        .filter(ActiveJob::status.eq(JobStatus::Starting) | ActiveJob::status.eq(JobStatus::Running))
        .get()
        .await?
        .into_iter()
        .map(|j| j.port)
        .collect();

    for port in PORT_START..=PORT_END {
        if used.contains(&port) {
            continue;
        }
        if UdpSocket::bind(("0.0.0.0", port as u16)).is_ok() {
            return Ok(Some(port));
        }
    }

    Ok(None)
}

pub async fn poll_active_jobs() -> laravel::Result<()> {
    let jobs = ActiveJob::query()
        .filter(ActiveJob::status.eq(JobStatus::Running) | ActiveJob::status.eq(JobStatus::Starting))
        .get()
        .await?;

    let active_moderated_ids: HashSet<i64> = ModerationAction::query()
        .filter(ModerationAction::is_active.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|a| a.user_id)
        .collect();

    let now_ts = laravel::now().timestamp();
    let mut active_ids = HashSet::new();
    let mut place_info_cache: HashMap<i64, (String, bool)> = HashMap::new();

    for mut job in jobs {
        if job.status == JobStatus::Starting {
            let ref_ts = job.last_heartbeat_at.unwrap_or(job.created_at).as_second();
            if now_ts.as_second().saturating_sub(ref_ts) < STALE_STARTING_SECS {
                active_ids.insert(job.job_id.clone());
                continue;
            }
        }

        active_ids.insert(job.job_id.clone());
        match query_client_state(&job.job_id).await {
            Ok((mut count, mut player_ids)) => {
                if !active_moderated_ids.is_empty() && !player_ids.is_empty() {
                    let mut to_kick = Vec::new();
                    for &uid in &player_ids {
                        if active_moderated_ids.contains(&uid)
                            && !matches!(User::find(uid).await, Ok(Some(u)) if u.is_admin)
                        {
                            to_kick.push(uid);
                        }
                    }
                    if !to_kick.is_empty() {
                        if let Err(err) = kick_players_from_job(&job.job_id, &to_kick).await {
                            tracing::warn!(%err, job_id = %job.job_id, ?to_kick, "failed to kick moderated players");
                        } else {
                            let kick_set: HashSet<i64> = to_kick.iter().copied().collect();
                            for &uid in &to_kick {
                                tickets::revoke_user(uid);
                                presence::clear_in_game(uid, None);
                            }
                            player_ids.retain(|uid| !kick_set.contains(uid));
                            count = count.saturating_sub(to_kick.len() as i32).max(0);
                        }
                    }
                }

                let place_info = if let Some(cached) = place_info_cache.get(&job.place_id) {
                    Some(cached.clone())
                } else if let Ok(Some(place)) = Asset::find(job.place_id).await {
                    let info = (place.name, place.is_public);
                    place_info_cache.insert(job.place_id, info.clone());
                    Some(info)
                } else {
                    None
                };

                if let Some((ref place_name, is_public)) = place_info {
                    presence::sync_job_players(
                        &job.job_id,
                        job.place_id,
                        place_name,
                        is_public,
                        &player_ids,
                    );
                }

                if count > 0 {
                    empty_since_map().lock().await.remove(&job.job_id);
                    if let Err(err) = touch_job(&job.job_id).await {
                        tracing::warn!(%err, job_id = %job.job_id, place_id = job.place_id, "closing dead gameserver job");
                        presence::clear_job(&job.job_id);
                        let _ = update!(job {
                            player_count: 0,
                            status: JobStatus::Closed,
                        })
                        .await;
                        continue;
                    }
                } else {
                    let should_close = {
                        let mut map = empty_since_map().lock().await;
                        let first_empty = *map.entry(job.job_id.clone()).or_insert_with(Instant::now);
                        first_empty.elapsed() >= Duration::from_secs(EMPTY_SHUTDOWN_SECS)
                    };
                    if should_close {
                        close_job(&job.job_id).await;
                        presence::clear_job(&job.job_id);
                        empty_since_map().lock().await.remove(&job.job_id);
                        let _ = update!(job {
                            player_count: 0,
                            status: JobStatus::Closed,
                            last_heartbeat_at: Some(now_ts),
                        })
                        .await;
                        continue;
                    }
                }

                let _ = update!(job {
                    player_count: count,
                    status: JobStatus::Running,
                    last_heartbeat_at: Some(now_ts),
                })
                .await;
            }
            Err(err) => {
                tracing::warn!(%err, job_id = %job.job_id, place_id = job.place_id, "closing dead gameserver job");
                presence::clear_job(&job.job_id);
                empty_since_map().lock().await.remove(&job.job_id);
                let _ = update!(job {
                    player_count: 0,
                    status: JobStatus::Closed,
                })
                .await;
            }
        }
    }

    empty_since_map()
        .lock()
        .await
        .retain(|id, _| active_ids.contains(id));

    Ok(())
}

pub async fn ensure_job(
    place: &Asset,
    requested_job_id: Option<&str>,
    app_url: &str,
) -> laravel::Result<EnsureJobOutcome> {
    let _guard = allocation_lock().lock().await;

    if let Some(target_id) = requested_job_id {
        let Some(mut job) = ActiveJob::query()
            .filter(
                ActiveJob::job_id.eq(target_id)
                    & ActiveJob::place_id.eq(place.id)
                    & ActiveJob::status.eq(JobStatus::Running),
            )
            .first()
            .await?
        else {
            return Ok(EnsureJobOutcome::GameEnded);
        };

        if touch_job(&job.job_id).await.is_err() {
            presence::clear_job(&job.job_id);
            let _ = update!(job {
                status: JobStatus::Closed,
                player_count: 0,
            })
            .await;
            return Ok(EnsureJobOutcome::GameEnded);
        }

        if job.player_count >= job.max_players {
            return Ok(EnsureJobOutcome::GameFull);
        }

        return Ok(EnsureJobOutcome::Ready(Box::new(job)));
    }

    let existing = ActiveJob::query()
        .filter(ActiveJob::place_id.eq(place.id) & ActiveJob::status.eq(JobStatus::Running))
        .order_by(ActiveJob::player_count.desc())
        .get()
        .await?;

    for mut job in existing {
        if touch_job(&job.job_id).await.is_err() {
            presence::clear_job(&job.job_id);
            let _ = update!(job {
                status: JobStatus::Closed,
                player_count: 0,
            })
            .await;
            continue;
        }
        if job.player_count < job.max_players {
            return Ok(EnsureJobOutcome::Ready(Box::new(job)));
        }
    }

    let Some(port) = allocate_port().await? else {
        return Ok(EnsureJobOutcome::NoServersAvailable);
    };

    let job_id = format!("game-{}", Uuid::new_v4());
    let host_address = public_host();
    let max_players = place.max_players.clamp(1, 32);

    let mut job = create!(ActiveJob {
        job_id: job_id.clone(),
        place_id: place.id,
        host_address,
        port,
        player_count: 0,
        max_players,
        status: JobStatus::Starting,
        pid: None::<i32>,
        last_heartbeat_at: Some(laravel::now().timestamp()),
    })
    .await?;

    match open_job(&job_id, place.id, port, app_url).await {
        Ok(()) => {
            update!(job {
                status: JobStatus::Running,
                last_heartbeat_at: Some(laravel::now().timestamp()),
            })
            .await?;
            Ok(EnsureJobOutcome::Ready(Box::new(job)))
        }
        Err(err) => {
            tracing::warn!(%err, job_id = %job.job_id, place_id = place.id, "failed to start gameserver job");
            let _ = update!(job {
                status: JobStatus::Closed,
            })
            .await;
            Ok(EnsureJobOutcome::Error(err))
        }
    }
}
