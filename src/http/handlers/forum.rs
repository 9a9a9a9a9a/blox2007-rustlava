use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::models::{
    AbuseReport, AbuseReportStatus, AbuseTargetType, Badge, Forum, ForumGroup, ForumPost, User,
    UserBadge,
};

const THREADS_PER_PAGE: usize = 25;
const POSTS_PER_PAGE: usize = 15;
const USERS_PER_PAGE: usize = 25;

static DEFAULT_FORUMS_READY: AtomicBool = AtomicBool::new(false);

pub async fn ensure_default_forums() -> laravel::Result<()> {
    if DEFAULT_FORUMS_READY.load(Ordering::Relaxed) {
        return Ok(());
    }

    let conn = laravel::db::default_connection()?;
    conn.query(
        "INSERT OR IGNORE INTO forum_groups (id, name, sort_order, created_at, updated_at) \
         VALUES (1, 'ROBLOX', 1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
    )
    .insert()
    .await?;

    let defaults = [
        (
            13_i64,
            1_i64,
            "General Discussion",
            "This is the place for conversation about all things ROBLOX.  Posts not pertaining to ROBLOX will be mercilessly pruned by our crack squad of moderators.",
            1_i32,
        ),
        (
            17_i64,
            1_i64,
            "Creations Gallery",
            "Discuss your ROBLOX creations and share the secrets of your success.  Post requests for help building and scripting here.",
            2_i32,
        ),
        (
            14_i64,
            1_i64,
            "Support, Bug Reports, Suggestions",
            "Having trouble or want to propose a way to make ROBLOX better?  Share your feedback here.  Please post requests for building and scripting help in the Creations Gallery.",
            3_i32,
        ),
        (
            18_i64,
            1_i64,
            "Off Topic",
            "Feel like talking about stuff other than ROBLOX?  Post here.",
            4_i32,
        ),
    ];

    for (id, group_id, name, description, sort_order) in defaults {
        conn.query(
            "INSERT OR IGNORE INTO forums (id, forum_group_id, name, description, sort_order, is_active, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
        )
        .bind(id)
        .bind(group_id)
        .bind(name)
        .bind(description)
        .bind(sort_order)
        .insert()
        .await?;
    }

    DEFAULT_FORUMS_READY.store(true, Ordering::Relaxed);
    Ok(())
}

fn format_number(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn format_forum_time(ts: Timestamp, now: Timestamp) -> (String, bool) {
    let ts_day = ts.strftime("%Y-%m-%d").to_string();
    let now_day = now.strftime("%Y-%m-%d").to_string();
    if ts_day == now_day {
        (ts.strftime("Today @ %I:%M %p").to_string(), true)
    } else {
        (ts.strftime("%d %b %Y %I:%M %p").to_string(), false)
    }
}

fn format_date_short(ts: Timestamp) -> String {
    ts.strftime("%d %b %Y").to_string()
}

fn format_post_date(ts: Timestamp) -> String {
    ts.strftime("%d %b %Y %I:%M %p").to_string()
}

fn format_profile_datetime(ts: Timestamp) -> String {
    ts.strftime("%m-%d-%Y %I:%M %p").to_string()
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn format_post_body_html(raw: &str) -> String {
    let escaped = html_escape(raw);
    escaped.replace("\r\n", "<br />").replace('\n', "<br />")
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn moderator_user_ids() -> laravel::Result<HashSet<i64>> {
    let mut mods = HashSet::new();
    let admins = User::query().filter(User::is_admin.eq(true)).get().await?;
    for a in admins {
        mods.insert(a.id);
    }
    if let Some(badge) = Badge::query()
        .filter(Badge::slug.eq("forum-moderator"))
        .first()
        .await?
    {
        let holders = UserBadge::query()
            .filter(UserBadge::badge_id.eq(badge.id))
            .get()
            .await?;
        for h in holders {
            mods.insert(h.user_id);
        }
    }
    Ok(mods)
}

async fn is_user_moderator(user: &User) -> laravel::Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    if let Some(badge) = Badge::query()
        .filter(Badge::slug.eq("forum-moderator"))
        .first()
        .await?
    {
        return Ok(UserBadge::query()
            .filter(UserBadge::user_id.eq(user.id) & UserBadge::badge_id.eq(badge.id))
            .first()
            .await?
            .is_some());
    }
    Ok(false)
}

#[derive(Serialize)]
struct ForumRow {
    id: i64,
    name: String,
    description: String,
    threads_count: String,
    posts_count: String,
    has_last_post: bool,
    last_post_time: String,
    last_post_is_today: bool,
    last_post_author: String,
    last_post_thread_id: i64,
    last_post_id: i64,
}

#[derive(Serialize)]
struct ForumGroupBlock {
    id: i64,
    name: String,
    forums: Vec<ForumRow>,
}

#[derive(Serialize)]
struct OnlineUserItem {
    username: String,
    is_moderator: bool,
}

#[derive(Serialize)]
struct ThreadListItem {
    id: i64,
    subject: String,
    author_name: String,
    replies_display: String,
    views: i64,
    icon_file: String,
    icon_title: String,
    is_pinned: bool,
    is_locked: bool,
    last_post_time: String,
    last_post_is_today: bool,
    last_post_author: String,
    last_post_id: i64,
    page_numbers: Vec<usize>,
}

#[derive(Serialize)]
struct PostViewItem {
    id: i64,
    subject: String,
    body_html: String,
    posted_at: String,
    author_id: i64,
    author_name: String,
    author_online: bool,
    author_last_active: String,
    author_joined: String,
    author_total_posts: usize,
    author_rank_icon: Option<String>,
    author_rank_alt: Option<String>,
    is_root: bool,
    is_alternate: bool,
    indent_px: usize,
    can_edit: bool,
    can_delete: bool,
    report_url: String,
}

#[derive(Serialize)]
struct SearchResultItem {
    post_id: i64,
    thread_id: i64,
    forum_id: i64,
    forum_name: String,
    subject: String,
    snippet: String,
    author_name: String,
    posted_at: String,
    is_alternate: bool,
}

#[derive(Serialize)]
struct MemberListItem {
    rank: usize,
    username: String,
    joined: String,
    last_active: String,
    post_count: usize,
}

#[derive(Serialize)]
struct RecentPostItem {
    post_id: i64,
    thread_id: i64,
    subject: String,
    posted_at: String,
    replies_count: usize,
    body_html: String,
    is_alternate: bool,
}

#[derive(Serialize)]
struct SimpleForumOption {
    id: i64,
    name: String,
}

#[laravel::query]
pub struct ForumGroupQuery {
    #[serde(alias = "ForumGroupID", alias = "forumgroupid")]
    pub forum_group_id: Option<i64>,
}

#[laravel::query]
pub struct ShowForumQuery {
    #[serde(alias = "ForumID", alias = "forumid")]
    pub forum_id: Option<i64>,
    #[serde(alias = "PageIndex", alias = "pageindex", alias = "page")]
    pub page_index: Option<usize>,
    #[serde(alias = "Days", alias = "days")]
    pub days: Option<i64>,
    #[serde(alias = "Search", alias = "search")]
    pub search: Option<String>,
}

#[laravel::query]
pub struct ShowPostQuery {
    #[serde(alias = "PostID", alias = "postid", alias = "ID", alias = "id")]
    pub post_id: Option<i64>,
    #[serde(alias = "PageIndex", alias = "pageindex", alias = "page")]
    pub page_index: Option<usize>,
    #[serde(alias = "SortOrder", alias = "sortorder")]
    pub sort_order: Option<i32>,
    #[serde(alias = "DisplayMode", alias = "displaymode")]
    pub display_mode: Option<String>,
}

#[laravel::query]
pub struct AddPostQuery {
    #[serde(alias = "ForumID", alias = "forumid")]
    pub forum_id: Option<i64>,
    #[serde(alias = "PostID", alias = "postid")]
    pub post_id: Option<i64>,
    #[serde(alias = "mode", alias = "Mode")]
    pub mode: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AddPostForm {
    pub forum_id: Option<i64>,
    pub reply_to_post_id: Option<i64>,
    #[validate(required, max_length(255))]
    pub subject: String,
    #[validate(required, max_length(16000))]
    pub body: String,
    pub is_pinned: Option<String>,
    pub is_locked: Option<String>,
    pub action: Option<String>,
}

#[laravel::query]
pub struct EditPostQuery {
    #[serde(alias = "PostID", alias = "postid")]
    pub post_id: Option<i64>,
    #[serde(alias = "ReturnUrl", alias = "returnurl")]
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct EditPostForm {
    #[validate(required, max_length(255))]
    pub subject: String,
    #[validate(required, max_length(16000))]
    pub body: String,
    pub is_pinned: Option<String>,
    pub is_locked: Option<String>,
    pub return_url: Option<String>,
}

#[laravel::query]
pub struct DeletePostQuery {
    #[serde(alias = "PostID", alias = "postid")]
    pub post_id: Option<i64>,
    #[serde(alias = "ReturnUrl", alias = "returnurl")]
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct DeletePostForm {
    pub post_id: i64,
    #[validate(max_length(2000))]
    pub reason: Option<String>,
    pub return_url: Option<String>,
}

#[laravel::query]
pub struct MoveThreadQuery {
    #[serde(alias = "PostID", alias = "postid", alias = "ThreadID", alias = "threadid")]
    pub post_id: Option<i64>,
    #[serde(alias = "ReturnUrl", alias = "returnurl")]
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct MoveThreadForm {
    pub thread_id: i64,
    pub target_forum_id: i64,
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ThreadActionForm {
    pub thread_id: i64,
    pub op: String,
    pub return_url: Option<String>,
}

#[laravel::query]
pub struct ModerateForumQuery {
    #[serde(alias = "ForumID", alias = "forumid")]
    pub forum_id: Option<i64>,
    #[serde(alias = "PageIndex", alias = "pageindex", alias = "page")]
    pub page_index: Option<usize>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ReportActionForm {
    pub report_id: i64,
    pub op: String,
}

#[derive(Serialize)]
struct ModerateForumRow {
    id: i64,
    name: String,
    description: String,
    threads_count: String,
    posts_count: String,
    open_reports: usize,
}

#[derive(Serialize)]
struct ModerateGroupBlock {
    name: String,
    forums: Vec<ModerateForumRow>,
}

#[derive(Serialize)]
struct ModerateReportRow {
    id: i64,
    post_id: i64,
    thread_id: i64,
    post_exists: bool,
    post_deleted: bool,
    post_subject: String,
    post_snippet: String,
    target_username: String,
    reporter_name: String,
    category: String,
    comment: String,
    created_at: String,
    is_alternate: bool,
}

#[derive(Serialize)]
struct ModeratePostRow {
    post_id: i64,
    thread_id: i64,
    forum_id: i64,
    forum_name: String,
    subject: String,
    snippet: String,
    body_html: String,
    author_name: String,
    posted_at: String,
    is_root: bool,
    is_pinned: bool,
    is_locked: bool,
    is_alternate: bool,
}

fn make_snippet(body: &str, max_chars: usize) -> String {
    let trimmed = body.trim();
    let snippet: String = trimmed.chars().take(max_chars).collect();
    if trimmed.chars().count() > max_chars {
        format!("{snippet}...")
    } else {
        snippet
    }
}

fn sanitize_forum_return_url(raw: Option<&str>, fallback: String) -> String {
    let Some(candidate) = raw.map(str::trim) else {
        return fallback;
    };
    if candidate.starts_with('/')
        && !candidate.starts_with("//")
        && !candidate.starts_with("/\\")
        && !candidate.chars().any(|c| c.is_control())
    {
        return candidate.to_owned();
    }
    fallback
}

async fn is_opt_user_moderator(user: Option<&User>) -> laravel::Result<bool> {
    match user {
        Some(u) => is_user_moderator(u).await,
        None => Ok(false),
    }
}

#[laravel::query]
pub struct SearchQuery {
    #[serde(alias = "SearchText", alias = "searchtext", alias = "q")]
    pub search_text: Option<String>,
    #[serde(alias = "ForumID", alias = "forumid")]
    pub forum_id: Option<i64>,
    #[serde(alias = "SearchFor", alias = "searchfor")]
    pub search_for: Option<i32>,
    #[serde(alias = "MatchType", alias = "matchtype")]
    pub match_type: Option<i32>,
    #[serde(alias = "PageSize", alias = "pagesize")]
    pub page_size: Option<usize>,
    #[serde(alias = "PageIndex", alias = "pageindex", alias = "page")]
    pub page_index: Option<usize>,
}

#[laravel::query]
pub struct MemberListQuery {
    #[serde(alias = "Letter", alias = "letter")]
    pub letter: Option<String>,
    #[serde(alias = "SortBy", alias = "sortby")]
    pub sort_by: Option<i32>,
    #[serde(alias = "SortDirection", alias = "sortdirection")]
    pub sort_direction: Option<i32>,
    #[serde(alias = "PageIndex", alias = "pageindex", alias = "page")]
    pub page_index: Option<usize>,
}

#[laravel::query]
pub struct UserProfileQuery {
    #[serde(alias = "UserName", alias = "username")]
    pub user_name: Option<String>,
    #[serde(alias = "UserID", alias = "userid", alias = "ID", alias = "id")]
    pub user_id: Option<i64>,
}

async fn build_group_blocks(
    group_filter: Option<i64>,
    now: Timestamp,
) -> laravel::Result<Vec<ForumGroupBlock>> {
    let groups = match group_filter {
        Some(gid) => ForumGroup::query()
            .filter(ForumGroup::id.eq(gid))
            .order_by(ForumGroup::sort_order.asc())
            .order_by(ForumGroup::id.asc())
            .get()
            .await?,
        None => ForumGroup::query()
            .order_by(ForumGroup::sort_order.asc())
            .order_by(ForumGroup::id.asc())
            .get()
            .await?,
    };

    let forums = Forum::query()
        .filter(Forum::is_active.eq(true))
        .order_by(Forum::sort_order.asc())
        .order_by(Forum::id.asc())
        .get()
        .await?;

    let all_posts = ForumPost::query()
        .filter(ForumPost::is_deleted.eq(false))
        .get()
        .await?;

    let users = User::query().get().await?;
    let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();

    let mut thread_counts: HashMap<i64, usize> = HashMap::new();
    let mut post_counts: HashMap<i64, usize> = HashMap::new();
    let mut latest_post: HashMap<i64, &ForumPost> = HashMap::new();

    for p in &all_posts {
        *post_counts.entry(p.forum_id).or_insert(0) += 1;
        if p.parent_post_id.is_none() {
            *thread_counts.entry(p.forum_id).or_insert(0) += 1;
        }
        let replace = match latest_post.get(&p.forum_id) {
            None => true,
            Some(prev) => p.created_at > prev.created_at || (p.created_at == prev.created_at && p.id > prev.id),
        };
        if replace {
            latest_post.insert(p.forum_id, p);
        }
    }

    let mut blocks = Vec::new();
    for g in groups {
        let mut rows = Vec::new();
        for f in forums.iter().filter(|f| f.forum_group_id == g.id) {
            let t_count = thread_counts.get(&f.id).copied().unwrap_or(0);
            let p_count = post_counts.get(&f.id).copied().unwrap_or(0);
            let (has_last_post, last_post_time, last_post_is_today, last_post_author, last_post_thread_id, last_post_id) =
                if let Some(lp) = latest_post.get(&f.id) {
                    let (t_str, is_today) = format_forum_time(lp.created_at, now);
                    let author = user_names
                        .get(&lp.user_id)
                        .cloned()
                        .unwrap_or_else(|| "Unknown".to_owned());
                    let tid = if lp.thread_id > 0 { lp.thread_id } else { lp.id };
                    (true, t_str, is_today, author, tid, lp.id)
                } else {
                    (false, String::new(), false, String::new(), 0, 0)
                };

            rows.push(ForumRow {
                id: f.id,
                name: f.name.clone(),
                description: f.description.clone(),
                threads_count: format_number(t_count),
                posts_count: format_number(p_count),
                has_last_post,
                last_post_time,
                last_post_is_today,
                last_post_author,
                last_post_thread_id,
                last_post_id,
            });
        }
        blocks.push(ForumGroupBlock {
            id: g.id,
            name: g.name,
            forums: rows,
        });
    }

    Ok(blocks)
}

fn build_page_window(current: usize, total: usize) -> Vec<usize> {
    if total <= 1 {
        return vec![1];
    }
    let mut pages = Vec::new();
    let start = current.saturating_sub(2).max(1);
    let end = (current + 2).min(total);
    for p in start..=end {
        pages.push(p);
    }
    if !pages.contains(&1) {
        pages.insert(0, 1);
    }
    if !pages.contains(&total) {
        pages.push(total);
    }
    pages
}

pub async fn index(auth: Auth<User>) -> laravel::Result<laravel::view::View> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;
    let now = laravel::now().timestamp();
    let current_time = now.strftime("%b %d, %I:%M %p").to_string();
    let groups = build_group_blocks(None, now).await?;
    let mods = moderator_user_ids().await?;

    let all_users = User::query().order_by(User::username.asc()).get().await?;
    let online_users: Vec<OnlineUserItem> = all_users
        .into_iter()
        .filter(|u| crate::presence::is_online(u.id, u.last_seen_at, now))
        .map(|u| OnlineUserItem {
            is_moderator: mods.contains(&u.id),
            username: u.username,
        })
        .collect();
    let online_count = online_users.len();
    let viewer_is_mod = current_user.as_ref().is_some_and(|u| mods.contains(&u.id));

    Ok(view(
        "forum.index",
        data! {
            current_user,
            viewer_is_mod,
            current_time,
            groups,
            online_users,
            online_count,
        },
    ))
}

pub async fn show_group(
    auth: Auth<User>,
    Query(query): Query<ForumGroupQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;
    let now = laravel::now().timestamp();
    let group_id = query.forum_group_id;
    let groups = build_group_blocks(group_id, now).await?;
    if group_id.is_some() && groups.is_empty() {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=15").into_response());
    }
    let group_name = if group_id.is_some() {
        groups.first().map(|g| g.name.clone())
    } else {
        None
    };

    let viewer_is_mod = is_opt_user_moderator(current_user.as_ref()).await?;

    Ok(view(
        "forum.group",
        data! {
            current_user,
            viewer_is_mod,
            groups,
            group_id,
            group_name,
        },
    )
    .into_response())
}

pub async fn show_forum(
    auth: Auth<User>,
    Query(query): Query<ShowForumQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;
    let Some(fid) = query.forum_id else {
        return Ok(Redirect::to("/Forum/Default.aspx").into_response());
    };
    let Some(forum) = Forum::find(fid).await? else {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=6").into_response());
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;

    if let Some(ref term) = query.search {
        let trimmed = term.trim();
        if !trimmed.is_empty() {
            return Ok(Redirect::to(format!(
                "/Forum/Search/default.aspx?ForumID={fid}&SearchText={}",
                url_encode_component(trimmed)
            ))
            .into_response());
        }
    }

    let now = laravel::now().timestamp();
    let days = query.days.unwrap_or(0);
    let cutoff = if days > 0 {
        Some(now.as_second().saturating_sub(days * 86_400))
    } else {
        None
    };

    let forum_posts = ForumPost::query()
        .filter(ForumPost::forum_id.eq(forum.id) & ForumPost::is_deleted.eq(false))
        .get()
        .await?;

    let users = User::query().get().await?;
    let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();

    let mut reply_counts: HashMap<i64, usize> = HashMap::new();
    let mut latest_in_thread: HashMap<i64, &ForumPost> = HashMap::new();
    let mut roots: Vec<&ForumPost> = Vec::new();

    for p in &forum_posts {
        let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
        if p.parent_post_id.is_none() {
            roots.push(p);
        } else {
            *reply_counts.entry(tid).or_insert(0) += 1;
        }
        let replace = match latest_in_thread.get(&tid) {
            None => true,
            Some(prev) => p.created_at > prev.created_at || (p.created_at == prev.created_at && p.id > prev.id),
        };
        if replace {
            latest_in_thread.insert(tid, p);
        }
    }

    roots.retain(|r| {
        if r.is_pinned {
            return true;
        }
        match cutoff {
            Some(min_sec) => r.last_reply_at.as_second() >= min_sec,
            None => true,
        }
    });

    roots.sort_by(|a, b| {
        b.is_pinned
            .cmp(&a.is_pinned)
            .then_with(|| b.last_reply_at.cmp(&a.last_reply_at))
            .then_with(|| b.id.cmp(&a.id))
    });

    let total_threads = roots.len();
    let total_pages = total_threads.div_ceil(THREADS_PER_PAGE).max(1);
    let page = query.page_index.unwrap_or(1).clamp(1, total_pages);
    let start = (page - 1) * THREADS_PER_PAGE;
    let end = (start + THREADS_PER_PAGE).min(total_threads);

    let mut threads = Vec::new();
    for r in &roots[start..end] {
        let replies = reply_counts.get(&r.id).copied().unwrap_or(0);
        let total_posts_in_thread = replies + 1;
        let thread_pages = total_posts_in_thread.div_ceil(POSTS_PER_PAGE);
        let page_numbers = if thread_pages > 1 {
            (1..=thread_pages.min(5)).collect()
        } else {
            Vec::new()
        };

        let last_post = latest_in_thread.get(&r.id).copied().unwrap_or(r);
        let (last_post_time, last_post_is_today) = if r.is_pinned {
            ("Pinned Post".to_owned(), true)
        } else {
            format_forum_time(last_post.created_at, now)
        };
        let last_post_author = user_names
            .get(&last_post.user_id)
            .cloned()
            .unwrap_or_else(|| "Unknown".to_owned());
        let author_name = user_names
            .get(&r.user_id)
            .cloned()
            .unwrap_or_else(|| "Unknown".to_owned());

        let (icon_file, icon_title) = if r.is_pinned && r.is_locked {
            ("topic-pinned&locked.gif", "Pinned and Locked Post")
        } else if r.is_pinned {
            ("topic-pinned.gif", "Pinned Post")
        } else if r.is_locked {
            ("topic-locked.gif", "Locked Post")
        } else if replies >= 15 || r.views >= 200 {
            ("topic-popular.gif", "Popular post")
        } else {
            ("topic_notread.gif", "Post (Not Read)")
        };

        threads.push(ThreadListItem {
            id: r.id,
            subject: r.subject.clone(),
            author_name,
            replies_display: if replies == 0 {
                "-".to_owned()
            } else {
                format_number(replies)
            },
            views: r.views,
            icon_file: icon_file.to_owned(),
            icon_title: icon_title.to_owned(),
            is_pinned: r.is_pinned,
            is_locked: r.is_locked,
            last_post_time,
            last_post_is_today,
            last_post_author,
            last_post_id: last_post.id,
            page_numbers,
        });
    }

    let pager_pages = build_page_window(page, total_pages);
    let group_id = group.as_ref().map(|g| g.id).unwrap_or(1);
    let group_name = group
        .as_ref()
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "ROBLOX".to_owned());

    let viewer_is_mod = is_opt_user_moderator(current_user.as_ref()).await?;

    Ok(view(
        "forum.show_forum",
        data! {
            current_user,
            viewer_is_mod,
            forum,
            group_id,
            group_name,
            threads,
            page,
            total_pages,
            pager_pages,
            days,
        },
    )
    .into_response())
}

pub async fn show_post(
    auth: Auth<User>,
    Query(query): Query<ShowPostQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;
    let Some(pid) = query.post_id else {
        return Ok(Redirect::to("/Forum/Default.aspx").into_response());
    };
    let Some(requested) = ForumPost::find(pid).await? else {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=2").into_response());
    };
    if requested.is_deleted {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=2").into_response());
    }

    let root_id = if requested.thread_id > 0 {
        requested.thread_id
    } else {
        requested.id
    };
    let Some(mut root_post) = ForumPost::find(root_id).await? else {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=2").into_response());
    };
    if root_post.is_deleted {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=2").into_response());
    }

    let next_views = root_post.views.saturating_add(1);
    let _ = update!(root_post { views: next_views }).await;

    let Some(forum) = Forum::find(root_post.forum_id).await? else {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=6").into_response());
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;
    let group_id = group.as_ref().map(|g| g.id).unwrap_or(1);
    let group_name = group
        .as_ref()
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "ROBLOX".to_owned());

    let sort_order = query.sort_order.unwrap_or(0);
    let display_mode = match query.display_mode.as_deref() {
        Some(m) if m.eq_ignore_ascii_case("Threaded") => "Threaded",
        _ => "Flat",
    };

    let mut thread_posts = ForumPost::query()
        .filter(ForumPost::thread_id.eq(root_id) & ForumPost::is_deleted.eq(false))
        .order_by(ForumPost::created_at.asc())
        .order_by(ForumPost::id.asc())
        .get()
        .await?;

    if thread_posts.is_empty() {
        thread_posts.push(root_post.clone());
    }

    let mut depth_map: HashMap<i64, usize> = HashMap::new();
    depth_map.insert(root_id, 0);
    if display_mode == "Threaded" {
        let mut children_map: HashMap<i64, Vec<ForumPost>> = HashMap::new();
        let mut root_opt = None;
        for p in thread_posts {
            if p.id == root_id || p.parent_post_id.is_none() {
                root_opt = Some(p);
            } else {
                let parent = p.parent_post_id.unwrap_or(root_id);
                children_map.entry(parent).or_default().push(p);
            }
        }
        let mut ordered = Vec::new();
        fn dfs(
            node: ForumPost,
            depth: usize,
            children_map: &mut HashMap<i64, Vec<ForumPost>>,
            depth_map: &mut HashMap<i64, usize>,
            out: &mut Vec<ForumPost>,
        ) {
            let id = node.id;
            depth_map.insert(id, depth);
            out.push(node);
            if let Some(kids) = children_map.remove(&id) {
                for k in kids {
                    dfs(k, depth + 1, children_map, depth_map, out);
                }
            }
        }
        if let Some(root) = root_opt {
            dfs(root, 0, &mut children_map, &mut depth_map, &mut ordered);
        }
        for (_, leftovers) in children_map {
            for p in leftovers {
                depth_map.insert(p.id, 1);
                ordered.push(p);
            }
        }
        thread_posts = ordered;
    } else if sort_order == 1 {
        thread_posts.reverse();
    }

    let total_posts = thread_posts.len();
    let total_pages = total_posts.div_ceil(POSTS_PER_PAGE).max(1);
    let page = query.page_index.unwrap_or(1).clamp(1, total_pages);
    let start = (page - 1) * POSTS_PER_PAGE;
    let end = (start + POSTS_PER_PAGE).min(total_posts);

    let all_posts_for_ranks = ForumPost::query()
        .filter(ForumPost::is_deleted.eq(false))
        .get()
        .await?;
    let mut user_post_counts: HashMap<i64, usize> = HashMap::new();
    for p in &all_posts_for_ranks {
        *user_post_counts.entry(p.user_id).or_insert(0) += 1;
    }
    let mut ranked: Vec<(i64, usize)> = user_post_counts.iter().map(|(&uid, &c)| (uid, c)).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut user_rank: HashMap<i64, usize> = HashMap::new();
    for (idx, (uid, count)) in ranked.into_iter().enumerate() {
        if count >= 5 {
            user_rank.insert(uid, idx + 1);
        }
    }

    let mods = moderator_user_ids().await?;
    let viewer_is_mod = match &current_user {
        Some(u) => mods.contains(&u.id),
        None => false,
    };

    let all_users = User::query().get().await?;
    let users_by_id: HashMap<i64, User> = all_users.into_iter().map(|u| (u.id, u)).collect();
    let now = laravel::now().timestamp();

    let return_url = url_encode_component(&format!(
        "/Forum/ShowPost.aspx?PostID={root_id}&PageIndex={page}"
    ));

    let mut posts = Vec::new();
    for (idx, p) in thread_posts[start..end].iter().enumerate() {
        let author = users_by_id.get(&p.user_id);
        let author_name = author
            .map(|u| u.username.clone())
            .unwrap_or_else(|| "Unknown".to_owned());
        let author_online = author
            .is_some_and(|u| crate::presence::is_online(u.id, u.last_seen_at, now));
        let author_last_active = author
            .and_then(|u| u.last_seen_at)
            .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
            .unwrap_or_else(|| "Never".to_owned());
        let author_joined = author
            .map(|u| format_date_short(u.created_at))
            .unwrap_or_else(|| "Unknown".to_owned());
        let author_total_posts = user_post_counts.get(&p.user_id).copied().unwrap_or(0);

        let (author_rank_icon, author_rank_alt) = if mods.contains(&p.user_id) {
            (
                Some("users_moderator.gif".to_owned()),
                Some("Forum Moderator".to_owned()),
            )
        } else if let Some(&rank) = user_rank.get(&p.user_id) {
            if rank <= 25 {
                (
                    Some("users_top25.gif".to_owned()),
                    Some("Top 25 Poster".to_owned()),
                )
            } else if rank <= 50 {
                (
                    Some("users_top50.gif".to_owned()),
                    Some("Top 50 Poster".to_owned()),
                )
            } else if rank <= 100 {
                (
                    Some("users_top100.gif".to_owned()),
                    Some("Top 100 Poster".to_owned()),
                )
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        let is_owner = current_user.as_ref().is_some_and(|u| u.id == p.user_id);
        let can_edit = viewer_is_mod || (is_owner && !root_post.is_locked);
        let can_delete = viewer_is_mod || is_owner;
        let depth = depth_map.get(&p.id).copied().unwrap_or(0);
        let indent_px = if display_mode == "Threaded" {
            depth.min(6) * 20
        } else {
            0
        };

        posts.push(PostViewItem {
            id: p.id,
            subject: p.subject.clone(),
            body_html: format_post_body_html(&p.body),
            posted_at: format_post_date(p.created_at),
            author_id: p.user_id,
            author_name,
            author_online,
            author_last_active,
            author_joined,
            author_total_posts,
            author_rank_icon,
            author_rank_alt,
            is_root: p.id == root_id,
            is_alternate: idx % 2 == 1,
            indent_px,
            can_edit,
            can_delete,
            report_url: format!("/AbuseReport/ForumPost.aspx?PostID={}&ReturnUrl={return_url}", p.id),
        });
    }

    let sibling_roots = ForumPost::query()
        .filter(
            ForumPost::forum_id.eq(forum.id)
                & ForumPost::is_deleted.eq(false)
                & ForumPost::parent_post_id.is_null(),
        )
        .order_by(ForumPost::is_pinned.desc())
        .order_by(ForumPost::last_reply_at.desc())
        .order_by(ForumPost::id.desc())
        .get()
        .await?;

    let mut prev_thread_id: Option<i64> = None;
    let mut next_thread_id: Option<i64> = None;
    if let Some(pos) = sibling_roots.iter().position(|t| t.id == root_id) {
        if pos > 0 {
            prev_thread_id = Some(sibling_roots[pos - 1].id);
        }
        if pos + 1 < sibling_roots.len() {
            next_thread_id = Some(sibling_roots[pos + 1].id);
        }
    }

    let pager_pages = build_page_window(page, total_pages);

    Ok(view(
        "forum.show_post",
        data! {
            current_user,
            forum,
            group_id,
            group_name,
            thread => root_post,
            posts,
            page,
            total_pages,
            pager_pages,
            sort_order,
            display_mode,
            prev_thread_id,
            next_thread_id,
            viewer_is_mod,
        },
    )
    .into_response())
}

pub async fn show_add_post(
    auth: Auth<User>,
    Query(query): Query<AddPostQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        let ret = if let Some(pid) = query.post_id {
            format!("/Forum/AddPost.aspx?PostID={pid}&mode=flat")
        } else if let Some(fid) = query.forum_id {
            format!("/Forum/AddPost.aspx?ForumID={fid}")
        } else {
            "/Forum/Default.aspx".to_owned()
        };
        return Ok(Redirect::to(format!(
            "/Login/Default.aspx?ReturnUrl={}",
            url_encode_component(&ret)
        ))
        .into_response());
    };

    let viewer_is_mod = is_user_moderator(&current_user).await?;

    if let Some(pid) = query.post_id {
        let Some(reply_to) = ForumPost::find(pid).await? else {
            return Err(laravel::abort(404));
        };
        if reply_to.is_deleted {
            return Err(laravel::abort(404));
        }
        let root_id = if reply_to.thread_id > 0 {
            reply_to.thread_id
        } else {
            reply_to.id
        };
        let Some(root_post) = ForumPost::find(root_id).await? else {
            return Err(laravel::abort(404));
        };
        if root_post.is_locked && !viewer_is_mod {
            return Ok(Redirect::to(format!("/Forum/ShowPost.aspx?PostID={root_id}")).into_response());
        }
        let Some(forum) = Forum::find(reply_to.forum_id).await? else {
            return Err(laravel::abort(404));
        };
        let group = ForumGroup::find(forum.forum_group_id).await?;
        let reply_author = User::find(reply_to.user_id)
            .await?
            .map(|u| u.username)
            .unwrap_or_else(|| "Unknown".to_owned());
        let default_subject = if reply_to.subject.starts_with("Re: ") {
            reply_to.subject.clone()
        } else {
            format!("Re: {}", reply_to.subject)
        };
        let reply_body_html = format_post_body_html(&reply_to.body);
        let reply_posted_at = format_post_date(reply_to.created_at);
        let group_id = group.as_ref().map(|g| g.id).unwrap_or(1);
        let group_name = group
            .as_ref()
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "ROBLOX".to_owned());

        return Ok(view(
            "forum.add_post",
            data! {
                current_user,
                forum,
                group_id,
                group_name,
                is_reply => true,
                reply_to_id => reply_to.id,
                reply_thread_id => root_id,
                reply_author,
                reply_posted_at,
                reply_subject => reply_to.subject,
                reply_body_html,
                default_subject,
                default_body => "",
                preview_subject => Option::<String>::None,
                preview_body_html => Option::<String>::None,
                viewer_is_mod,
                cancel_url => format!("/Forum/ShowPost.aspx?PostID={root_id}"),
            },
        )
        .into_response());
    }

    let Some(fid) = query.forum_id else {
        return Ok(Redirect::to("/Forum/Default.aspx").into_response());
    };
    let Some(forum) = Forum::find(fid).await? else {
        return Err(laravel::abort(404));
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;
    let group_id = group.as_ref().map(|g| g.id).unwrap_or(1);
    let group_name = group
        .as_ref()
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "ROBLOX".to_owned());

    Ok(view(
        "forum.add_post",
        data! {
            current_user,
            forum,
            group_id,
            group_name,
            is_reply => false,
            reply_to_id => Option::<i64>::None,
            reply_thread_id => Option::<i64>::None,
            reply_author => "",
            reply_posted_at => "",
            reply_subject => "",
            reply_body_html => "",
            default_subject => "",
            default_body => "",
            preview_subject => Option::<String>::None,
            preview_body_html => Option::<String>::None,
            viewer_is_mod,
            cancel_url => format!("/Forum/ShowForum.aspx?ForumID={fid}"),
        },
    )
    .into_response())
}

pub async fn submit_add_post(
    auth: Auth<User>,
    Valid(form): Valid<AddPostForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Default.aspx").into_response());
    };

    let viewer_is_mod = is_user_moderator(&current_user).await?;
    let subject = form.subject.trim().to_owned();
    let body = form.body.trim().to_owned();
    if subject.is_empty() {
        invalid!("subject" => "You must supply a subject.");
    }
    if body.is_empty() {
        invalid!("body" => "You must supply a message body.");
    }

    let is_preview = form
        .action
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case("Preview"));

    if let Some(reply_id) = form.reply_to_post_id {
        let Some(reply_to) = ForumPost::find(reply_id).await? else {
            return Err(laravel::abort(404));
        };
        if reply_to.is_deleted {
            return Err(laravel::abort(404));
        }
        let root_id = if reply_to.thread_id > 0 {
            reply_to.thread_id
        } else {
            reply_to.id
        };
        let Some(mut root_post) = ForumPost::find(root_id).await? else {
            return Err(laravel::abort(404));
        };
        if root_post.is_locked && !viewer_is_mod {
            return Err(laravel::abort(403));
        }

        if is_preview {
            let Some(forum) = Forum::find(reply_to.forum_id).await? else {
                return Err(laravel::abort(404));
            };
            let group = ForumGroup::find(forum.forum_group_id).await?;
            let reply_author = User::find(reply_to.user_id)
                .await?
                .map(|u| u.username)
                .unwrap_or_else(|| "Unknown".to_owned());
            return Ok(view(
                "forum.add_post",
                data! {
                    current_user,
                    forum,
                    group_id => group.as_ref().map(|g| g.id).unwrap_or(1),
                    group_name => group.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "ROBLOX".to_owned()),
                    is_reply => true,
                    reply_to_id => reply_to.id,
                    reply_thread_id => root_id,
                    reply_author,
                    reply_posted_at => format_post_date(reply_to.created_at),
                    reply_subject => reply_to.subject,
                    reply_body_html => format_post_body_html(&reply_to.body),
                    default_subject => subject.clone(),
                    default_body => body.clone(),
                    preview_subject => Some(subject),
                    preview_body_html => Some(format_post_body_html(&body)),
                    viewer_is_mod,
                    cancel_url => format!("/Forum/ShowPost.aspx?PostID={root_id}"),
                },
            )
            .into_response());
        }

        let now = laravel::now().timestamp();
        let post = create!(ForumPost {
            forum_id: reply_to.forum_id,
            thread_id: root_id,
            parent_post_id: Some(reply_to.id),
            user_id: current_user.id,
            subject,
            body,
            last_reply_at: now,
        })
        .await?;

        let _ = update!(root_post { last_reply_at: now }).await;

        let total_posts = ForumPost::query()
            .filter(ForumPost::thread_id.eq(root_id) & ForumPost::is_deleted.eq(false))
            .count()
            .await? as usize;
        let last_page = total_posts.div_ceil(POSTS_PER_PAGE).max(1);

        return Ok(Redirect::to(format!(
            "/Forum/ShowPost.aspx?PostID={root_id}&PageIndex={last_page}#{}",
            post.id
        ))
        .into_response());
    }

    let Some(fid) = form.forum_id else {
        return Err(laravel::abort(400));
    };
    let Some(forum) = Forum::find(fid).await? else {
        return Err(laravel::abort(404));
    };

    if is_preview {
        let group = ForumGroup::find(forum.forum_group_id).await?;
        return Ok(view(
            "forum.add_post",
            data! {
                current_user,
                forum,
                group_id => group.as_ref().map(|g| g.id).unwrap_or(1),
                group_name => group.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "ROBLOX".to_owned()),
                is_reply => false,
                reply_to_id => Option::<i64>::None,
                reply_thread_id => Option::<i64>::None,
                reply_author => "",
                reply_posted_at => "",
                reply_subject => "",
                reply_body_html => "",
                default_subject => subject.clone(),
                default_body => body.clone(),
                preview_subject => Some(subject),
                preview_body_html => Some(format_post_body_html(&body)),
                viewer_is_mod,
                cancel_url => format!("/Forum/ShowForum.aspx?ForumID={fid}"),
            },
        )
        .into_response());
    }

    let is_pinned = viewer_is_mod && form.is_pinned.is_some();
    let is_locked = viewer_is_mod && form.is_locked.is_some();
    let now = laravel::now().timestamp();

    let mut post = create!(ForumPost {
        forum_id: forum.id,
        thread_id: 0_i64,
        parent_post_id: None::<i64>,
        user_id: current_user.id,
        subject,
        body,
        is_pinned,
        is_locked,
        last_reply_at: now,
    })
    .await?;

    let post_id = post.id;
    update!(post { thread_id: post_id }).await?;

    Ok(Redirect::to(format!("/Forum/ShowPost.aspx?PostID={post_id}")).into_response())
}

pub async fn show_edit_post(
    auth: Auth<User>,
    Query(query): Query<EditPostQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Default.aspx").into_response());
    };
    let Some(pid) = query.post_id else {
        return Err(laravel::abort(404));
    };
    let Some(post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };
    if post.is_deleted {
        return Err(laravel::abort(404));
    }

    let viewer_is_mod = is_user_moderator(&current_user).await?;
    if post.user_id != current_user.id && !viewer_is_mod {
        return Err(laravel::abort(403));
    }

    let root_id = if post.thread_id > 0 {
        post.thread_id
    } else {
        post.id
    };
    let (thread_is_locked, thread_is_pinned) = if root_id == post.id {
        (post.is_locked, post.is_pinned)
    } else if let Some(root) = ForumPost::find(root_id).await? {
        (root.is_locked, root.is_pinned)
    } else {
        (post.is_locked, post.is_pinned)
    };
    let post_author = User::find(post.user_id)
        .await?
        .map(|u| u.username)
        .unwrap_or_else(|| "Unknown".to_owned());
    let Some(forum) = Forum::find(post.forum_id).await? else {
        return Err(laravel::abort(404));
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;
    let default_return = format!("/Forum/ShowPost.aspx?PostID={root_id}#{pid}");
    let return_url = query
        .return_url
        .as_deref()
        .map(|r| sanitize_forum_return_url(Some(r), default_return.clone()));
    let cancel_url = return_url.clone().unwrap_or(default_return);

    Ok(view(
        "forum.edit_post",
        data! {
            current_user,
            viewer_is_mod,
            forum,
            group_id => group.as_ref().map(|g| g.id).unwrap_or(1),
            group_name => group.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "ROBLOX".to_owned()),
            post,
            post_author,
            root_id,
            thread_is_locked,
            thread_is_pinned,
            return_url => return_url.unwrap_or_default(),
            cancel_url,
        },
    )
    .into_response())
}

pub async fn submit_edit_post(
    auth: Auth<User>,
    Query(query): Query<EditPostQuery>,
    Valid(form): Valid<EditPostForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Default.aspx").into_response());
    };
    let Some(pid) = query.post_id else {
        return Err(laravel::abort(404));
    };
    let Some(mut post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };
    if post.is_deleted {
        return Err(laravel::abort(404));
    }

    let viewer_is_mod = is_user_moderator(&current_user).await?;
    if post.user_id != current_user.id && !viewer_is_mod {
        return Err(laravel::abort(403));
    }

    let subject = form.subject.trim().to_owned();
    let body = form.body.trim().to_owned();
    if subject.is_empty() {
        invalid!("subject" => "You must supply a subject.");
    }
    if body.is_empty() {
        invalid!("body" => "You must supply a message body.");
    }

    let root_id = if post.thread_id > 0 {
        post.thread_id
    } else {
        post.id
    };

    if viewer_is_mod {
        let is_locked = form.is_locked.is_some();
        let is_pinned = form.is_pinned.is_some();
        if post.id == root_id {
            update!(post {
                subject,
                body,
                is_locked,
                is_pinned,
            })
            .await?;
        } else {
            update!(post {
                subject,
                body,
                is_locked,
            })
            .await?;
            if let Some(mut root) = ForumPost::find(root_id).await? {
                let _ = update!(root {
                    is_locked,
                    is_pinned,
                })
                .await;
            }
        }
    } else {
        update!(post { subject, body }).await?;
    }

    let dest = sanitize_forum_return_url(
        form.return_url.as_deref().or(query.return_url.as_deref()),
        format!("/Forum/ShowPost.aspx?PostID={root_id}#{pid}"),
    );
    Ok(Redirect::to(dest).into_response())
}

pub async fn show_delete_post(
    auth: Auth<User>,
    Query(query): Query<DeletePostQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Default.aspx").into_response());
    };
    let Some(pid) = query.post_id else {
        return Err(laravel::abort(404));
    };
    let Some(post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };
    if post.is_deleted {
        return Err(laravel::abort(404));
    }

    let viewer_is_mod = is_user_moderator(&current_user).await?;
    if post.user_id != current_user.id && !viewer_is_mod {
        return Err(laravel::abort(403));
    }

    let root_id = if post.thread_id > 0 {
        post.thread_id
    } else {
        post.id
    };
    let reply_count = if post.parent_post_id.is_none() {
        ForumPost::query()
            .filter(
                ForumPost::thread_id.eq(root_id)
                    & ForumPost::id.ne(post.id)
                    & ForumPost::is_deleted.eq(false),
            )
            .count()
            .await? as usize
    } else {
        0
    };
    let post_author = User::find(post.user_id)
        .await?
        .map(|u| u.username)
        .unwrap_or_else(|| "Unknown".to_owned());
    let Some(forum) = Forum::find(post.forum_id).await? else {
        return Err(laravel::abort(404));
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;
    let default_cancel = format!("/Forum/ShowPost.aspx?PostID={root_id}#{pid}");
    let return_url = query
        .return_url
        .as_deref()
        .map(|r| sanitize_forum_return_url(Some(r), default_cancel.clone()));
    let cancel_url = return_url.clone().unwrap_or(default_cancel);

    Ok(view(
        "forum.delete_post",
        data! {
            current_user,
            viewer_is_mod,
            forum,
            group_id => group.as_ref().map(|g| g.id).unwrap_or(1),
            group_name => group.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "ROBLOX".to_owned()),
            post,
            post_author,
            reply_count,
            return_url => return_url.unwrap_or_default(),
            cancel_url,
        },
    )
    .into_response())
}

pub async fn delete_post(
    auth: Auth<User>,
    Valid(form): Valid<DeletePostForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Err(laravel::abort(403));
    };
    let Some(mut post) = ForumPost::find(form.post_id).await? else {
        return Err(laravel::abort(404));
    };
    let viewer_is_mod = is_user_moderator(&current_user).await?;
    if post.user_id != current_user.id && !viewer_is_mod {
        return Err(laravel::abort(403));
    }

    let forum_id = post.forum_id;
    let is_root = post.parent_post_id.is_none();
    let root_id = if post.thread_id > 0 {
        post.thread_id
    } else {
        post.id
    };

    let mut deleted_ids = HashSet::new();
    deleted_ids.insert(post.id);

    if is_root {
        let all_in_thread = ForumPost::query()
            .filter(ForumPost::thread_id.eq(root_id))
            .get()
            .await?;
        for mut item in all_in_thread {
            deleted_ids.insert(item.id);
            let _ = update!(item { is_deleted: true }).await;
        }
        let _ = update!(post { is_deleted: true }).await;
    } else {
        update!(post { is_deleted: true }).await?;
    }

    if viewer_is_mod {
        let open_reports = AbuseReport::query()
            .filter(
                AbuseReport::target_type.eq(AbuseTargetType::ForumPost)
                    & AbuseReport::status.eq(AbuseReportStatus::Open),
            )
            .get()
            .await?;
        for mut rep in open_reports {
            if rep.target_id.is_some_and(|tid| deleted_ids.contains(&tid)) {
                let _ = update!(rep {
                    status: AbuseReportStatus::Resolved,
                    resolved_by: Some(current_user.id),
                })
                .await;
            }
        }
    }

    let fallback = if is_root {
        format!("/Forum/ShowForum.aspx?ForumID={forum_id}")
    } else {
        format!("/Forum/ShowPost.aspx?PostID={root_id}")
    };
    let dest = sanitize_forum_return_url(form.return_url.as_deref(), fallback);
    Ok(Redirect::to(dest).into_response())
}

pub async fn show_move_thread(
    auth: Auth<User>,
    Query(query): Query<MoveThreadQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Default.aspx").into_response());
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }
    let Some(pid) = query.post_id else {
        return Err(laravel::abort(404));
    };
    let Some(post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };
    if post.is_deleted {
        return Err(laravel::abort(404));
    }
    let root_id = if post.thread_id > 0 {
        post.thread_id
    } else {
        post.id
    };
    let Some(thread) = ForumPost::find(root_id).await? else {
        return Err(laravel::abort(404));
    };
    if thread.is_deleted {
        return Err(laravel::abort(404));
    }
    let Some(forum) = Forum::find(thread.forum_id).await? else {
        return Err(laravel::abort(404));
    };
    let group = ForumGroup::find(forum.forum_group_id).await?;
    let reply_count = ForumPost::query()
        .filter(
            ForumPost::thread_id.eq(root_id)
                & ForumPost::id.ne(root_id)
                & ForumPost::is_deleted.eq(false),
        )
        .count()
        .await? as usize;
    let thread_author = User::find(thread.user_id)
        .await?
        .map(|u| u.username)
        .unwrap_or_else(|| "Unknown".to_owned());
    let thread_body_html = format_post_body_html(&thread.body);
    let forum_options: Vec<SimpleForumOption> = Forum::query()
        .filter(Forum::is_active.eq(true))
        .order_by(Forum::sort_order.asc())
        .order_by(Forum::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|f| SimpleForumOption {
            id: f.id,
            name: f.name,
        })
        .collect();
    let default_cancel = format!("/Forum/ShowPost.aspx?PostID={root_id}");
    let return_url = query
        .return_url
        .as_deref()
        .map(|r| sanitize_forum_return_url(Some(r), default_cancel.clone()));
    let cancel_url = return_url.clone().unwrap_or(default_cancel);

    Ok(view(
        "forum.move_thread",
        data! {
            current_user,
            viewer_is_mod => true,
            forum,
            group_id => group.as_ref().map(|g| g.id).unwrap_or(1),
            group_name => group.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "ROBLOX".to_owned()),
            thread,
            thread_author,
            thread_body_html,
            reply_count,
            forum_options,
            return_url => return_url.unwrap_or_default(),
            cancel_url,
        },
    )
    .into_response())
}

pub async fn submit_move_thread(
    auth: Auth<User>,
    Valid(form): Valid<MoveThreadForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Err(laravel::abort(403));
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }
    let Some(target_forum) = Forum::find(form.target_forum_id).await? else {
        return Err(laravel::abort(404));
    };
    let Some(mut root) = ForumPost::find(form.thread_id).await? else {
        return Err(laravel::abort(404));
    };
    let root_id = if root.thread_id > 0 {
        root.thread_id
    } else {
        root.id
    };

    let all_in_thread = ForumPost::query()
        .filter(ForumPost::thread_id.eq(root_id))
        .get()
        .await?;
    for mut item in all_in_thread {
        let _ = update!(item {
            forum_id: target_forum.id,
        })
        .await;
    }
    let _ = update!(root {
        forum_id: target_forum.id,
    })
    .await;

    let dest = sanitize_forum_return_url(
        form.return_url.as_deref(),
        format!("/Forum/ShowPost.aspx?PostID={root_id}"),
    );
    Ok(Redirect::to(dest).into_response())
}

pub async fn thread_action(
    auth: Auth<User>,
    Valid(form): Valid<ThreadActionForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Err(laravel::abort(403));
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }
    let Some(mut root) = ForumPost::find(form.thread_id).await? else {
        return Err(laravel::abort(404));
    };
    match form.op.as_str() {
        "pin" => {
            update!(root { is_pinned: true }).await?;
        }
        "unpin" => {
            update!(root { is_pinned: false }).await?;
        }
        "lock" => {
            update!(root { is_locked: true }).await?;
        }
        "unlock" => {
            update!(root { is_locked: false }).await?;
        }
        _ => return Err(laravel::abort(400)),
    }

    let dest = sanitize_forum_return_url(
        form.return_url.as_deref(),
        format!("/Forum/ShowPost.aspx?PostID={}", form.thread_id),
    );
    Ok(Redirect::to(dest).into_response())
}

pub async fn moderate_home(auth: Auth<User>) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Moderate/default.aspx").into_response(),
        );
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }

    let raw_groups = ForumGroup::query()
        .order_by(ForumGroup::sort_order.asc())
        .order_by(ForumGroup::id.asc())
        .get()
        .await?;
    let all_forums = Forum::query()
        .filter(Forum::is_active.eq(true))
        .order_by(Forum::sort_order.asc())
        .order_by(Forum::id.asc())
        .get()
        .await?;
    let forum_names: HashMap<i64, String> = all_forums
        .iter()
        .map(|f| (f.id, f.name.clone()))
        .collect();

    let all_posts = ForumPost::query()
        .order_by(ForumPost::created_at.desc())
        .order_by(ForumPost::id.desc())
        .get()
        .await?;
    let post_by_id: HashMap<i64, &ForumPost> = all_posts.iter().map(|p| (p.id, p)).collect();
    let users = User::query().get().await?;
    let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();

    let raw_reports = AbuseReport::query()
        .filter(
            AbuseReport::target_type.eq(AbuseTargetType::ForumPost)
                & AbuseReport::status.eq(AbuseReportStatus::Open),
        )
        .order_by(AbuseReport::id.desc())
        .get()
        .await?;

    let mut forum_open_reports: HashMap<i64, usize> = HashMap::new();
    let mut open_reports = Vec::new();
    for (idx, r) in raw_reports.into_iter().enumerate() {
        let pid = r.target_id.unwrap_or(0);
        let post_opt = post_by_id.get(&pid).copied();
        if let Some(p) = post_opt {
            *forum_open_reports.entry(p.forum_id).or_insert(0) += 1;
        }
        let target_username = r
            .target_user_id
            .and_then(|uid| user_names.get(&uid).cloned())
            .or_else(|| post_opt.and_then(|p| user_names.get(&p.user_id).cloned()))
            .unwrap_or_else(|| "Unknown".to_owned());
        let reporter_name = r
            .reporter_id
            .and_then(|uid| user_names.get(&uid).cloned())
            .unwrap_or_else(|| "Unknown".to_owned());
        open_reports.push(ModerateReportRow {
            id: r.id,
            post_id: pid,
            thread_id: post_opt
                .map(|p| if p.thread_id > 0 { p.thread_id } else { p.id })
                .unwrap_or(pid),
            post_exists: post_opt.is_some(),
            post_deleted: post_opt.is_some_and(|p| p.is_deleted),
            post_subject: post_opt
                .map(|p| p.subject.clone())
                .unwrap_or_else(|| format!("Post #{pid}")),
            post_snippet: post_opt
                .map(|p| make_snippet(&p.body, 140))
                .unwrap_or_default(),
            target_username,
            reporter_name,
            category: r.category,
            comment: r.comment,
            created_at: r.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
            is_alternate: idx % 2 == 1,
        });
    }

    let mut thread_counts: HashMap<i64, usize> = HashMap::new();
    let mut post_counts: HashMap<i64, usize> = HashMap::new();
    let mut root_flags: HashMap<i64, (bool, bool)> = HashMap::new();
    for p in &all_posts {
        if p.is_deleted {
            continue;
        }
        *post_counts.entry(p.forum_id).or_insert(0) += 1;
        if p.parent_post_id.is_none() {
            *thread_counts.entry(p.forum_id).or_insert(0) += 1;
            root_flags.insert(p.id, (p.is_pinned, p.is_locked));
        }
    }

    let groups: Vec<ModerateGroupBlock> = raw_groups
        .into_iter()
        .map(|g| {
            let forums = all_forums
                .iter()
                .filter(|f| f.forum_group_id == g.id)
                .map(|f| ModerateForumRow {
                    id: f.id,
                    name: f.name.clone(),
                    description: f.description.clone(),
                    threads_count: format_number(thread_counts.get(&f.id).copied().unwrap_or(0)),
                    posts_count: format_number(post_counts.get(&f.id).copied().unwrap_or(0)),
                    open_reports: forum_open_reports.get(&f.id).copied().unwrap_or(0),
                })
                .collect();
            ModerateGroupBlock {
                name: g.name,
                forums,
            }
        })
        .collect();

    let recent_posts: Vec<ModeratePostRow> = all_posts
        .iter()
        .filter(|p| !p.is_deleted)
        .take(30)
        .enumerate()
        .map(|(idx, p)| {
            let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
            let (is_pinned, is_locked) = root_flags
                .get(&tid)
                .copied()
                .unwrap_or((p.is_pinned, p.is_locked));
            ModeratePostRow {
                post_id: p.id,
                thread_id: tid,
                forum_id: p.forum_id,
                forum_name: forum_names
                    .get(&p.forum_id)
                    .cloned()
                    .unwrap_or_else(|| "Forum".to_owned()),
                subject: p.subject.clone(),
                snippet: make_snippet(&p.body, 140),
                body_html: format_post_body_html(&p.body),
                author_name: user_names
                    .get(&p.user_id)
                    .cloned()
                    .unwrap_or_else(|| "Unknown".to_owned()),
                posted_at: format_post_date(p.created_at),
                is_root: p.parent_post_id.is_none(),
                is_pinned,
                is_locked,
                is_alternate: idx % 2 == 1,
            }
        })
        .collect();

    Ok(view(
        "forum.moderate_home",
        data! {
            current_user,
            viewer_is_mod => true,
            groups,
            open_reports,
            recent_posts,
        },
    )
    .into_response())
}

pub async fn moderate_forum(
    auth: Auth<User>,
    Query(query): Query<ModerateForumQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/Moderate/default.aspx").into_response(),
        );
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }
    let Some(fid) = query.forum_id else {
        return Ok(Redirect::to("/Forum/Moderate/default.aspx").into_response());
    };
    let Some(forum) = Forum::find(fid).await? else {
        return Err(laravel::abort(404));
    };

    let all_posts = ForumPost::query()
        .filter(ForumPost::forum_id.eq(fid) & ForumPost::is_deleted.eq(false))
        .order_by(ForumPost::created_at.desc())
        .order_by(ForumPost::id.desc())
        .get()
        .await?;
    let users = User::query().get().await?;
    let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();

    let mut root_flags: HashMap<i64, (bool, bool)> = HashMap::new();
    for p in &all_posts {
        if p.parent_post_id.is_none() {
            root_flags.insert(p.id, (p.is_pinned, p.is_locked));
        }
    }

    let total_pages = all_posts.len().div_ceil(POSTS_PER_PAGE).max(1);
    let page = query.page_index.unwrap_or(1).clamp(1, total_pages);
    let start = (page - 1) * POSTS_PER_PAGE;
    let end = (start + POSTS_PER_PAGE).min(all_posts.len());
    let pager_pages = build_page_window(page, total_pages);

    let posts: Vec<ModeratePostRow> = all_posts[start..end]
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
            let (is_pinned, is_locked) = root_flags
                .get(&tid)
                .copied()
                .unwrap_or((p.is_pinned, p.is_locked));
            ModeratePostRow {
                post_id: p.id,
                thread_id: tid,
                forum_id: forum.id,
                forum_name: forum.name.clone(),
                subject: p.subject.clone(),
                snippet: make_snippet(&p.body, 140),
                body_html: format_post_body_html(&p.body),
                author_name: user_names
                    .get(&p.user_id)
                    .cloned()
                    .unwrap_or_else(|| "Unknown".to_owned()),
                posted_at: format_post_date(p.created_at),
                is_root: p.parent_post_id.is_none(),
                is_pinned,
                is_locked,
                is_alternate: idx % 2 == 1,
            }
        })
        .collect();

    let current_url = format!("/Forum/Moderate/ModerateForum.aspx?ForumID={fid}&PageIndex={page}");

    Ok(view(
        "forum.moderate_forum",
        data! {
            current_user,
            viewer_is_mod => true,
            forum,
            posts,
            page,
            total_pages,
            pager_pages,
            current_url,
        },
    )
    .into_response())
}

pub async fn moderate_report_action(
    auth: Auth<User>,
    Valid(form): Valid<ReportActionForm>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Err(laravel::abort(403));
    };
    if !is_user_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }
    let Some(mut report) = AbuseReport::find(form.report_id).await? else {
        return Err(laravel::abort(404));
    };
    if report.target_type != AbuseTargetType::ForumPost {
        return Err(laravel::abort(403));
    }
    let status = match form.op.as_str() {
        "resolve" => AbuseReportStatus::Resolved,
        "dismiss" => AbuseReportStatus::Dismissed,
        _ => return Err(laravel::abort(400)),
    };
    update!(report {
        status,
        resolved_by: Some(current_user.id),
    })
    .await?;

    Ok(Redirect::to("/Forum/Moderate/default.aspx").into_response())
}

pub async fn search(
    auth: Auth<User>,
    Query(query): Query<SearchQuery>,
) -> laravel::Result<laravel::view::View> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;

    let mut forums = Forum::query()
        .filter(Forum::is_active.eq(true))
        .order_by(Forum::name.asc())
        .get()
        .await?;
    let forum_names: HashMap<i64, String> = forums.iter().map(|f| (f.id, f.name.clone())).collect();
    let forum_options: Vec<SimpleForumOption> = forums
        .drain(..)
        .map(|f| SimpleForumOption {
            id: f.id,
            name: f.name,
        })
        .collect();

    let search_text = query
        .search_text
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let forum_id = query.forum_id.unwrap_or(0);
    let search_for = query.search_for.unwrap_or(0);
    let match_type = query.match_type.unwrap_or(0);
    let page_size = match query.page_size.unwrap_or(25) {
        10 => 10,
        50 => 50,
        _ => 25,
    };

    let mut results = Vec::new();
    let mut total_results = 0usize;
    let mut total_pages = 1usize;
    let mut page = 1usize;
    let searched = !search_text.is_empty();

    if searched {
        let all_posts = ForumPost::query()
            .filter(ForumPost::is_deleted.eq(false))
            .order_by(ForumPost::created_at.desc())
            .order_by(ForumPost::id.desc())
            .get()
            .await?;
        let users = User::query().get().await?;
        let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();

        let needle_lower = search_text.to_ascii_lowercase();
        let words: Vec<&str> = needle_lower.split_whitespace().collect();

        let matched: Vec<&ForumPost> = all_posts
            .iter()
            .filter(|p| {
                if forum_id > 0 && p.forum_id != forum_id {
                    return false;
                }
                if search_for == 1 {
                    let author = user_names
                        .get(&p.user_id)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    return match match_type {
                        2 => author == needle_lower,
                        _ => author.contains(&needle_lower),
                    };
                }
                let hay = format!(
                    "{} {}",
                    p.subject.to_ascii_lowercase(),
                    p.body.to_ascii_lowercase()
                );
                match match_type {
                    1 => words.iter().any(|w| hay.contains(w)),
                    2 => hay.contains(&needle_lower),
                    _ => words.iter().all(|w| hay.contains(w)),
                }
            })
            .collect();

        total_results = matched.len();
        total_pages = total_results.div_ceil(page_size).max(1);
        page = query.page_index.unwrap_or(1).clamp(1, total_pages);
        let start = (page - 1) * page_size;
        let end = (start + page_size).min(total_results);

        for (idx, p) in matched[start..end].iter().enumerate() {
            let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
            let snippet_raw: String = p.body.chars().take(180).collect();
            let snippet = if p.body.chars().count() > 180 {
                format!("{snippet_raw}...")
            } else {
                snippet_raw
            };
            results.push(SearchResultItem {
                post_id: p.id,
                thread_id: tid,
                forum_id: p.forum_id,
                forum_name: forum_names
                    .get(&p.forum_id)
                    .cloned()
                    .unwrap_or_else(|| "Forum".to_owned()),
                subject: p.subject.clone(),
                snippet,
                author_name: user_names
                    .get(&p.user_id)
                    .cloned()
                    .unwrap_or_else(|| "Unknown".to_owned()),
                posted_at: format_post_date(p.created_at),
                is_alternate: idx % 2 == 1,
            });
        }
    }

    let pager_pages = build_page_window(page, total_pages);
    let viewer_is_mod = is_opt_user_moderator(current_user.as_ref()).await?;

    Ok(view(
        "forum.search",
        data! {
            current_user,
            viewer_is_mod,
            forum_options,
            search_text,
            forum_id,
            search_for,
            match_type,
            page_size,
            searched,
            results,
            total_results,
            page,
            total_pages,
            pager_pages,
        },
    ))
}

pub async fn show_all_users(
    auth: Auth<User>,
    Query(query): Query<MemberListQuery>,
) -> laravel::Result<laravel::view::View> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;

    let letter = query
        .letter
        .as_deref()
        .map(str::trim)
        .filter(|s| s.len() == 1 && s.chars().all(|c| c.is_ascii_alphabetic()))
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    let sort_by = query.sort_by.unwrap_or(0);
    let sort_dir = query.sort_direction.unwrap_or(0);

    let all_posts = ForumPost::query()
        .filter(ForumPost::is_deleted.eq(false))
        .get()
        .await?;
    let mut post_counts: HashMap<i64, usize> = HashMap::new();
    for p in &all_posts {
        *post_counts.entry(p.user_id).or_insert(0) += 1;
    }

    let mut users = User::query().get().await?;
    if !letter.is_empty() {
        let ch = letter.chars().next().unwrap();
        users.retain(|u| {
            u.username
                .chars()
                .next()
                .is_some_and(|first| first.to_ascii_uppercase() == ch)
        });
    }

    users.sort_by(|a, b| {
        let ord = match sort_by {
            1 => a
                .username
                .to_ascii_lowercase()
                .cmp(&b.username.to_ascii_lowercase()),
            3 => a
                .last_seen_at
                .unwrap_or(a.created_at)
                .cmp(&b.last_seen_at.unwrap_or(b.created_at)),
            4 => post_counts
                .get(&a.id)
                .copied()
                .unwrap_or(0)
                .cmp(&post_counts.get(&b.id).copied().unwrap_or(0)),
            _ => a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)),
        };
        if sort_dir == 1 { ord.reverse() } else { ord }
    });

    let total_users = users.len();
    let total_pages = total_users.div_ceil(USERS_PER_PAGE).max(1);
    let page = query.page_index.unwrap_or(1).clamp(1, total_pages);
    let start = (page - 1) * USERS_PER_PAGE;
    let end = (start + USERS_PER_PAGE).min(total_users);

    let members: Vec<MemberListItem> = users[start..end]
        .iter()
        .enumerate()
        .map(|(i, u)| MemberListItem {
            rank: start + i + 1,
            username: u.username.clone(),
            joined: format_date_short(u.created_at),
            last_active: format_date_short(u.last_seen_at.unwrap_or(u.created_at)),
            post_count: post_counts.get(&u.id).copied().unwrap_or(0),
        })
        .collect();

    let alphabet: Vec<String> = ('A'..='Z').map(|c| c.to_string()).collect();
    let pager_pages = build_page_window(page, total_pages);
    let viewer_is_mod = is_opt_user_moderator(current_user.as_ref()).await?;

    Ok(view(
        "forum.members",
        data! {
            current_user,
            viewer_is_mod,
            alphabet,
            letter,
            sort_by,
            sort_dir,
            members,
            page,
            total_pages,
            pager_pages,
        },
    ))
}

pub async fn user_profile(
    auth: Auth<User>,
    Query(query): Query<UserProfileQuery>,
) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let current_user = auth.user().await?;

    let target = if let Some(uid) = query.user_id {
        User::find(uid).await?
    } else if let Some(ref name) = query.user_name {
        let trimmed = name.trim();
        let exact = User::query().filter(User::username.eq(trimmed)).first().await?;
        if exact.is_some() {
            exact
        } else {
            let lower = trimmed.to_ascii_lowercase();
            User::query()
                .get()
                .await?
                .into_iter()
                .find(|u| u.username.to_ascii_lowercase() == lower)
        }
    } else {
        current_user.clone()
    };

    let Some(profile_user) = target else {
        return Ok(Redirect::to("/Forum/Msgs/default.aspx?MessageId=14").into_response());
    };

    let all_posts = ForumPost::query()
        .filter(ForumPost::is_deleted.eq(false))
        .get()
        .await?;
    let total_site_posts = all_posts.len();

    let mut reply_counts_by_parent: HashMap<i64, usize> = HashMap::new();
    for p in &all_posts {
        if let Some(parent_id) = p.parent_post_id {
            *reply_counts_by_parent.entry(parent_id).or_insert(0) += 1;
        }
    }

    let mut user_posts: Vec<&ForumPost> = all_posts
        .iter()
        .filter(|p| p.user_id == profile_user.id)
        .collect();
    let user_post_count = user_posts.len();
    user_posts.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));

    let pct = if total_site_posts > 0 {
        (user_post_count as f64 / total_site_posts as f64) * 100.0
    } else {
        0.0
    };
    let post_stats_text = format!(
        "{} has contributed to {} out of {} total posts ({:.2}% of total).",
        profile_user.username,
        format_number(user_post_count),
        format_number(total_site_posts),
        pct
    );

    let recent_posts: Vec<RecentPostItem> = user_posts
        .into_iter()
        .take(10)
        .enumerate()
        .map(|(idx, p)| {
            let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
            RecentPostItem {
                post_id: p.id,
                thread_id: tid,
                subject: p.subject.clone(),
                posted_at: p.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
                replies_count: reply_counts_by_parent.get(&p.id).copied().unwrap_or(0),
                body_html: format_post_body_html(&p.body),
                is_alternate: idx % 2 == 0,
            }
        })
        .collect();

    let joined_str = format_profile_datetime(profile_user.created_at);
    let last_login_str = format_profile_datetime(profile_user.last_seen_at.unwrap_or(profile_user.created_at));
    let viewer_is_mod = is_opt_user_moderator(current_user.as_ref()).await?;

    Ok(view(
        "forum.user_profile",
        data! {
            current_user,
            viewer_is_mod,
            profile_user,
            joined_str,
            last_login_str,
            post_stats_text,
            recent_posts,
        },
    )
    .into_response())
}

pub async fn my_forums(auth: Auth<User>) -> laravel::Result<Response> {
    ensure_default_forums().await?;
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Forum/User/MyForums.aspx").into_response());
    };

    let all_posts = ForumPost::query()
        .filter(ForumPost::is_deleted.eq(false))
        .get()
        .await?;
    let users = User::query().get().await?;
    let user_names: HashMap<i64, String> = users.into_iter().map(|u| (u.id, u.username)).collect();
    let now = laravel::now().timestamp();

    let my_thread_ids: HashSet<i64> = all_posts
        .iter()
        .filter(|p| p.user_id == current_user.id)
        .map(|p| if p.thread_id > 0 { p.thread_id } else { p.id })
        .collect();

    let mut reply_counts: HashMap<i64, usize> = HashMap::new();
    let mut latest_in_thread: HashMap<i64, &ForumPost> = HashMap::new();
    let mut roots: Vec<&ForumPost> = Vec::new();

    for p in &all_posts {
        let tid = if p.thread_id > 0 { p.thread_id } else { p.id };
        if !my_thread_ids.contains(&tid) {
            continue;
        }
        if p.parent_post_id.is_none() {
            roots.push(p);
        } else {
            *reply_counts.entry(tid).or_insert(0) += 1;
        }
        let replace = match latest_in_thread.get(&tid) {
            None => true,
            Some(prev) => p.created_at > prev.created_at || (p.created_at == prev.created_at && p.id > prev.id),
        };
        if replace {
            latest_in_thread.insert(tid, p);
        }
    }

    roots.sort_by(|a, b| b.last_reply_at.cmp(&a.last_reply_at).then_with(|| b.id.cmp(&a.id)));

    let threads: Vec<ThreadListItem> = roots
        .into_iter()
        .take(50)
        .map(|r| {
            let replies = reply_counts.get(&r.id).copied().unwrap_or(0);
            let last_post = latest_in_thread.get(&r.id).copied().unwrap_or(r);
            let (last_post_time, last_post_is_today) = format_forum_time(last_post.created_at, now);
            let last_post_author = user_names
                .get(&last_post.user_id)
                .cloned()
                .unwrap_or_else(|| "Unknown".to_owned());
            let author_name = user_names
                .get(&r.user_id)
                .cloned()
                .unwrap_or_else(|| "Unknown".to_owned());
            let (icon_file, icon_title) = if r.is_pinned && r.is_locked {
                ("topic-pinned&locked.gif", "Pinned and Locked Post")
            } else if r.is_pinned {
                ("topic-pinned.gif", "Pinned Post")
            } else if r.is_locked {
                ("topic-locked.gif", "Locked Post")
            } else if replies >= 15 || r.views >= 200 {
                ("topic-popular.gif", "Popular post")
            } else {
                ("topic_notread.gif", "Post (Not Read)")
            };
            ThreadListItem {
                id: r.id,
                subject: r.subject.clone(),
                author_name,
                replies_display: if replies == 0 {
                    "-".to_owned()
                } else {
                    format_number(replies)
                },
                views: r.views,
                icon_file: icon_file.to_owned(),
                icon_title: icon_title.to_owned(),
                is_pinned: r.is_pinned,
                is_locked: r.is_locked,
                last_post_time,
                last_post_is_today,
                last_post_author,
                last_post_id: last_post.id,
                page_numbers: Vec::new(),
            }
        })
        .collect();

    let viewer_is_mod = is_user_moderator(&current_user).await?;

    Ok(view(
        "forum.my_forums",
        data! {
            current_user,
            viewer_is_mod,
            threads,
        },
    )
    .into_response())
}

pub async fn create_user_redirect() -> Redirect {
    Redirect::to("/Login/New.aspx")
}

#[laravel::query]
pub struct ForumMsgsQuery {
    #[serde(alias = "MessageId", alias = "MessageID", alias = "messageid")]
    pub message_id: Option<i64>,
}

pub async fn msgs(
    auth: Auth<User>,
    Query(query): Query<ForumMsgsQuery>,
) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    let (message_title, message_body) = match query.message_id.unwrap_or(1) {
        2 => (
            "Error: Unknown post",
            "The post you requested does not exist.",
        ),
        3 => (
            "Error: Unable to post",
            "You do not have permission to post in this forum.",
        ),
        4 => (
            "Error: Duplicate post",
            "You have attempted to make a duplicate post.",
        ),
        6 => (
            "Error: Unknown forum",
            "The forum you requested does not exist.",
        ),
        9 => (
            "Error: Access denied",
            "You do not have permission to perform the requested action.",
        ),
        11 => (
            "Error: Post locked",
            "This thread has been locked and cannot be replied to.",
        ),
        14 => (
            "Error: User Does Not Exist",
            "The user you attempted to view does not exist.",
        ),
        15 => (
            "Error: Unknown forum group",
            "The forum group you requested does not exist.",
        ),
        16 => (
            "Error: Account not approved",
            "Your account has not been approved.",
        ),
        17 => (
            "Error: Invalid parameters",
            "Invalid parameters were passed to the page.",
        ),
        _ => (
            "Error: Unable to process request",
            "An error has occurred while processing your request.",
        ),
    };

    Ok(view(
        "forum.msgs",
        data! {
            current_user,
            message_title,
            message_body,
        },
    )
    .into_response())
}
