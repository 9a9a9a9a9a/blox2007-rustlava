use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use laravel::auth::Auth;
use laravel::http::Response;
use laravel::prelude::*;
use sha2::{Digest, Sha256};
use tokio::fs;

use crate::models::User;

#[derive(Clone)]
struct FileDigest {
    mtime_secs: u64,
    size: u64,
    sha256: String,
}

static DIGEST_CACHE: OnceLock<Mutex<HashMap<PathBuf, FileDigest>>> = OnceLock::new();

fn digest_cache() -> &'static Mutex<HashMap<PathBuf, FileDigest>> {
    DIGEST_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn file_meta_and_sha256(path: &Path) -> Option<(u64, String)> {
    let meta = fs::metadata(path).await.ok()?;
    let size = meta.len();
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Some(cached) = digest_cache()
        .lock()
        .ok()
        .and_then(|map| map.get(path).cloned())
        && cached.size == size
        && cached.mtime_secs == mtime_secs
    {
        return Some((size, cached.sha256));
    }

    let path_owned = path.to_path_buf();
    let sha256 = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        use std::io::Read;
        let mut file = std::fs::File::open(&path_owned)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            hex.push_str(&format!("{b:02x}"));
        }
        Ok(hex)
    })
    .await
    .ok()?
    .ok()?;

    if let Ok(mut map) = digest_cache().lock() {
        map.insert(
            path.to_path_buf(),
            FileDigest {
                mtime_secs,
                size,
                sha256: sha256.clone(),
            },
        );
    }

    Some((size, sha256))
}

async fn serve_install_file(
    candidates: &[&str],
    content_type: &str,
    download_name: &str,
) -> laravel::Result<Response> {
    for candidate in candidates {
        let path = PathBuf::from(candidate);
        if let Ok(bytes) = fs::read(&path).await {
            return Ok(Response::new(bytes)
                .with_header("content-type", content_type)
                .with_header(
                    "content-disposition",
                    format!("attachment; filename=\"{download_name}\""),
                ));
        }
    }

    Err(laravel::abort(404))
}

fn xml_escape_attr(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub async fn show_default(auth: Auth<User>) -> laravel::Result<laravel::view::View> {
    let current_user = auth.user().await?;
    let has_setup = PathBuf::from("storage/app/install/Blox2007Launcher.exe").exists()
        || PathBuf::from("storage/app/install/blox2007-launcher").exists();
    Ok(view("install.default", data! { current_user, has_setup }))
}

pub async fn show_launch_game(auth: Auth<User>) -> laravel::Result<laravel::view::View> {
    let current_user = auth.user().await?;
    Ok(view("install.launch_game", data! { current_user }))
}

pub async fn download_launcher_win() -> laravel::Result<Response> {
    serve_install_file(
        &[
            "storage/app/install/Blox2007Launcher.exe",
            "public/Install/Blox2007Launcher.exe",
        ],
        "application/octet-stream",
        "Blox2007Launcher.exe",
    )
    .await
}

pub async fn download_launcher_linux() -> laravel::Result<Response> {
    serve_install_file(
        &[
            "storage/app/install/blox2007-launcher",
            "public/Install/blox2007-launcher",
        ],
        "application/octet-stream",
        "blox2007-launcher",
    )
    .await
}

pub async fn download_package_win() -> laravel::Result<Response> {
    serve_install_file(
        &[
            "storage/app/install/Blox2007Client-windows.zip",
            "storage/app/install/Blox2007Client.zip",
            "public/Install/Blox2007Client-windows.zip",
        ],
        "application/zip",
        "Blox2007Client-windows.zip",
    )
    .await
}

pub async fn download_package_linux() -> laravel::Result<Response> {
    serve_install_file(
        &[
            "storage/app/install/Blox2007Client-linux.tar.gz",
            "public/Install/Blox2007Client-linux.tar.gz",
        ],
        "application/gzip",
        "Blox2007Client-linux.tar.gz",
    )
    .await
}

pub async fn manifest_xml() -> laravel::Result<Response> {
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let base_attr = xml_escape_attr(&app_url);
    let auth_attr = xml_escape_attr(&format!("{app_url}/Login/Negotiate.ashx"));

    let mut binaries_xml = String::new();
    if let Some((size, sha256)) =
        file_meta_and_sha256(Path::new("storage/app/install/Blox2007Launcher.exe")).await
    {
        let url = xml_escape_attr(&format!("{app_url}/Install/Blox2007Launcher.exe"));
        binaries_xml.push_str(&format!(
            "    <binary os=\"windows\" arch=\"x86_64\" filename=\"Blox2007Launcher.exe\" url=\"{url}\" sha256=\"{sha256}\" size=\"{size}\" />\n"
        ));
    }
    if let Some((size, sha256)) =
        file_meta_and_sha256(Path::new("storage/app/install/blox2007-launcher")).await
    {
        let url = xml_escape_attr(&format!("{app_url}/Install/blox2007-launcher"));
        binaries_xml.push_str(&format!(
            "    <binary os=\"linux\" arch=\"x86_64\" filename=\"blox2007-launcher\" url=\"{url}\" sha256=\"{sha256}\" size=\"{size}\" />\n"
        ));
    }

    let mut packages_xml = String::new();
    if let Some((size, sha256)) =
        file_meta_and_sha256(Path::new("storage/app/install/Blox2007Client-windows.zip")).await
    {
        let url = xml_escape_attr(&format!("{app_url}/Install/Blox2007Client-windows.zip"));
        packages_xml.push_str(&format!(
            "      <package os=\"windows\" format=\"zip\" url=\"{url}\" sha256=\"{sha256}\" size=\"{size}\" exe=\"Roblox.exe\" studioExe=\"Roblox.exe\" processName=\"Roblox.exe\" studioProcessName=\"Roblox.exe\" />\n"
        ));
    }
    if let Some((size, sha256)) =
        file_meta_and_sha256(Path::new("storage/app/install/Blox2007Client-linux.tar.gz")).await
    {
        let url = xml_escape_attr(&format!("{app_url}/Install/Blox2007Client-linux.tar.gz"));
        packages_xml.push_str(&format!(
            "      <package os=\"linux\" format=\"tar.gz\" url=\"{url}\" sha256=\"{sha256}\" size=\"{size}\" exe=\"Roblox\" studioExe=\"Roblox\" processName=\"Roblox\" studioProcessName=\"Roblox\" />\n"
        ));
    }

    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<blox2007Manifest version="1" baseUrl="{base_attr}" authUrl="{auth_attr}">
  <launcher version="1.0.0">
{binaries_xml}  </launcher>
  <schemes>
    <scheme name="roblox-june2007" friendlyName="ROBLOX (June 2007)" defaultClient="2007" />
    <scheme name="roblox-june2007-studio" friendlyName="ROBLOX Studio (June 2007)" defaultClient="2007" />
  </schemes>
  <clients>
    <client id="2007" name="ROBLOX" version="0.3.676.0" kind="player" scheme="roblox-june2007">
      <args mode="play">-BaseUrl "{{baseUrl}}" -Script "{{joinUrl}}"</args>
      <args mode="edit">-BaseUrl "{{baseUrl}}" -Script "{{joinUrl}}"</args>
      <args mode="ide">-BaseUrl "{{baseUrl}}"</args>
{packages_xml}    </client>
  </clients>
</blox2007Manifest>
"#
    );

    Ok(Response::new(xml).with_header("content-type", "application/xml; charset=utf-8"))
}
