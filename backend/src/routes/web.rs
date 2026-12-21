use laravel::prelude::*;

use crate::http::handlers::spa;

pub fn routes(route: &mut Router) {
    route.get("/", spa::show);
    route.fallback(spa::show);
}
