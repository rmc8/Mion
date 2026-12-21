use laravel::testing::prelude::*;

#[laravel::test]
async fn the_spa_index_is_served(app: Application) {
    app.get("/").await.assert_ok();
    app.get("/podcasts").await.assert_ok();
}

#[laravel::test]
async fn unknown_api_and_media_paths_return_json_404(app: Application) {
    app.get("/api/v1/does-not-exist")
        .await
        .assert_status(404)
        .assert_json(json!({
            "error_code": "NOT_FOUND",
            "message": "API endpoint not found."
        }));

    app.get("/media/episodes/does-not-exist")
        .await
        .assert_status(404)
        .assert_json(json!({
            "error_code": "NOT_FOUND",
            "message": "Resource not found."
        }));
}
