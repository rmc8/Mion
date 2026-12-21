use laravel::prelude::*;
use serde_json::json;

use crate::support::api_error::ApiError;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    route.fallback(async || ApiError::not_found("API endpoint not found."));
}
