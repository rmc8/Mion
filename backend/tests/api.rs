use laravel::testing::prelude::*;

#[laravel::test]
async fn the_api_reports_laravels_version(app: Application) {
    app.get("/api/v1/version")
        .await
        .assert_ok()
        .assert_json(json!({ "mion": env!("CARGO_PKG_VERSION"), "laravel": laravel::VERSION }));
}

#[laravel::test]
async fn the_health_endpoint_checks_the_database(app: Application) {
    app.get("/up")
        .await
        .assert_ok()
        .assert_json(json!({ "status": "ok", "database": "ok" }));
}
