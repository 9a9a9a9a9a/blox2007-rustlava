use std::net::Ipv4Addr;
use std::process::Command;

use laravel::config::Env;

pub fn resolve_host(env: &Env) -> String {
    if let Some(host) = env.get::<String>("SERVER_HOST") {
        let trimmed = host.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
            return trimmed.to_owned();
        }
    }

    detect_tailscale_ipv4().unwrap_or_else(|| "0.0.0.0".to_owned())
}

pub fn resolve_app_url(env: &Env, port: u16) -> String {
    if let Some(url) = env.get::<String>("APP_URL") {
        let trimmed = url.trim().trim_end_matches('/');
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("auto") {
            return trimmed.to_owned();
        }
    }

    let host = detect_tailscale_ipv4().unwrap_or_else(|| {
        let resolved = resolve_host(env);
        if resolved == "0.0.0.0" || resolved == "::" {
            "127.0.0.1".to_owned()
        } else {
            resolved
        }
    });
    format!("http://{host}:{port}")
}

pub fn detect_tailscale_ipv4() -> Option<String> {
    let output = Command::new("tailscale").args(["ip", "-4"]).output().ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8(output.stdout).ok()?;
    for line in stdout.lines() {
        let candidate = line.trim();
        if candidate.parse::<Ipv4Addr>().is_ok() {
            return Some(candidate.to_owned());
        }
    }

    None
}
