use std::time::UNIX_EPOCH;

use http::{HeaderMap, StatusCode};
use laravel::http::Response;
use tokio::fs;

fn file_etag(meta: &std::fs::Metadata) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("\"{mtime:x}-{:x}\"", meta.len())
}

pub async fn show(headers: HeaderMap) -> laravel::Result<Response> {
    let path = laravel::config().app.public_path("CSS/Roblox.css");
    let meta = fs::metadata(&path).await?;
    let etag = file_etag(&meta);

    if headers
        .get(http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == etag)
    {
        return Ok(Response::new(Vec::<u8>::new())
            .with_status(StatusCode::NOT_MODIFIED)
            .with_header("etag", etag)
            .with_header("cache-control", "public, max-age=3600"));
    }

    let css = fs::read_to_string(&path).await?;

    Ok(Response::new(css)
        .with_header("content-type", "text/css; charset=utf-8")
        .with_header("etag", etag)
        .with_header("cache-control", "public, max-age=3600"))
}

pub async fn favicon(headers: HeaderMap) -> laravel::Result<Response> {
    let path = laravel::config().app.public_path("roblox.ico");
    let meta = fs::metadata(&path).await?;
    let etag = file_etag(&meta);

    if headers
        .get(http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == etag)
    {
        return Ok(Response::new(Vec::<u8>::new())
            .with_status(StatusCode::NOT_MODIFIED)
            .with_header("etag", etag)
            .with_header("cache-control", "public, max-age=86400"));
    }

    let bytes = fs::read(&path).await?;

    Ok(Response::new(bytes)
        .with_header("content-type", "image/x-icon")
        .with_header("etag", etag)
        .with_header("cache-control", "public, max-age=86400"))
}
