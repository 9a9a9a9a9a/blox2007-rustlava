use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "sqlite",
            ConnectionConfig::new("sqlite://storage/app/database.sqlite?mode=rwc")
                .initialize("PRAGMA journal_mode = WAL")
                .initialize("PRAGMA synchronous = NORMAL")
                .initialize("PRAGMA busy_timeout = 5000")
                .initialize("PRAGMA foreign_keys = ON"),
        )
        .apply_env(env);

    database
}
