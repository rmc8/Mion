use laravel::prelude::*;

use crate::http::handlers::{metrics, spa};

pub fn routes(route: &mut Router) {
    route.get("/metrics", metrics::prometheus);
    route.get("/", spa::show);
    route.fallback(spa::show);
}
