use laravel::foundation::ApplicationBuilder;
use laravel::{Application, model};

use crate::http::handlers::health;
use crate::http::middleware::example_middleware;
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .api_prefix("/api/v1")
                .channels(routes::channels::routes)
                .routes(|route| {
                    route.get("/up", health::show);
                });
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
