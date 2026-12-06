use laravel::config::app::App;
use laravel::config::{self, Env};

use crate::config::tailscale;

#[config::section]
fn app(env: &Env) -> App {
    let mut app = App::from_env(env);
    let port = env.get::<u16>("SERVER_PORT").unwrap_or(8000);
    app.url = tailscale::resolve_app_url(env, port);
    app
}
