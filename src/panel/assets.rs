use axum::{Router, routing::get};

use super::Panel;
use crate::{
    panel_core::PAGE_PATHS,
    panel_http::{self, index},
};

pub(super) fn routes() -> Router<Panel> {
    let mut router = panel_http::routes().route("/", get(index));
    for &path in PAGE_PATHS.iter().skip(1) {
        router = router
            .route(path, get(index))
            .route(&format!("{path}/"), get(index));
    }
    // Both plugin pages and /plugins/{id}/settings use the panel entry point.
    router.route("/plugins/{*path}", get(index))
}
