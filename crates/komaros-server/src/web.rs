use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

fn lookup(path: &str) -> Option<(&'static str, &'static [u8])> {
    WEB_ASSETS
        .iter()
        .find(|(name, _, _)| *name == path)
        .map(|(_, mime, bytes)| (*mime, *bytes))
}

/// Serve the panel. Unknown paths inside the SPA fall back to index.html; API
/// paths are left to the router.
pub async fn serve(uri: Uri) -> Response {
    let raw = uri.path().trim_start_matches('/');
    let path = if raw.is_empty() { "index.html" } else { raw };
    if let Some((mime, bytes)) = lookup(path) {
        let cache = if path.starts_with("assets/") {
            "public, max-age=3600"
        } else {
            "no-cache"
        };
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache)],
            bytes,
        )
            .into_response();
    }
    if path.starts_with("api/") || path.starts_with("v1/") || path == "ws" {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match lookup("index.html") {
        Some((mime, bytes)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        None => (StatusCode::INTERNAL_SERVER_ERROR, "web assets missing").into_response(),
    }
}

pub fn asset_count() -> usize {
    WEB_ASSETS.len()
}
