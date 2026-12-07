use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "web/dist/"]
struct DashboardAssets;

pub async fn serve_dashboard(uri: Uri) -> Response {
    let req_path = uri.path().trim_start_matches('/');
    let path = if req_path.is_empty() {
        "index.html"
    } else {
        req_path
    };

    if let Some(file) = DashboardAssets::get(path) {
        return asset_response(path, file.data.into_owned());
    }

    // SPA fallback for client-side routes (only when not looking for a missing static asset file)
    if !path.contains('.') || path == "index.html" {
        if let Some(index) = DashboardAssets::get("index.html") {
            return asset_response("index.html", index.data.into_owned());
        }
    }

    (StatusCode::NOT_FOUND, "Not found").into_response()
}

fn asset_response(path: &str, data: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut res = (StatusCode::OK, data).into_response();
    if let Ok(val) = HeaderValue::from_str(mime.as_ref()) {
        res.headers_mut().insert(CONTENT_TYPE, val);
    }
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    res.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    res
}
