use laravel::config::server::Server;
use laravel::config::{self, Env};

use crate::config::tailscale;

#[config::section]
fn server(env: &Env) -> Server {
    let mut server = Server::from_env(env);
    server.host = tailscale::resolve_host(env);
    server
}
