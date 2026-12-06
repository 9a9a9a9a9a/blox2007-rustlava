use laravel::foundation::ApplicationBuilder;
use laravel::http::layer;
use laravel::time::ToSpan;
use laravel::{Application, model};

use crate::gameserver;
use crate::http::middleware::{
    CheckMaintenanceMode, CheckUserModeration, NormalizeWebFormsPathLayer,
    RenderForbiddenAsNotFound,
};
use crate::models::User;
use crate::routes;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(laravel::db::migrations!("database/migrations"))
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).api(routes::api::routes).health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.prepend(layer(NormalizeWebFormsPathLayer));
            middleware.web(|web| {
                web.append(CheckMaintenanceMode);
                web.append(CheckUserModeration);
                web.append(RenderForbiddenAsNotFound);
            });
        })
        .with_ticks(|ticks, _| {
            ticks
                .every(15.seconds(), gameserver::poll_active_jobs)
                .name("gameserver-monitor")
                .immediately();
        })
        .booted(|_| async {
            crate::seeders::sync_roblox_admin_password().await;
            Ok(())
        })
}

pub fn create() -> Application {
    configure().create()
}
