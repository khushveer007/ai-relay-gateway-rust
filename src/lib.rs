pub mod admin;
pub mod background;
pub mod config;
pub mod crypto;
pub mod db;
pub mod domain;
pub mod proxy;
pub mod security;
pub mod state;
pub mod static_assets;
pub mod upstream;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{any, get};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::admin::admin_router;
use crate::db::models::now_ms;
use crate::proxy::forward::{handle_models, handle_proxy};
use crate::state::AppState;
use crate::static_assets::serve_dashboard;

async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_s": state.runtime.started_at.elapsed().as_secs(),
        "ts": now_ms()
    }))
}

async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();
    if !db_ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "ok": false, "error": "database unavailable" })),
        );
    }
    let cfg = state.runtime.config.load();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "config_version": cfg.version,
            "providers": cfg.providers.len()
        })),
    )
}

async fn api_not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}

/// Build the complete Axum router with proxy, admin API, operational probes, security headers, and embedded SPA.
pub fn build_router(state: AppState) -> Router {
    let proxy_cors = if state.config.cors_allowed_origins.is_empty() {
        CorsLayer::new()
            .allow_origin(AllowOrigin::any())
            .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
            .allow_headers(AllowHeaders::any())
    } else {
        let origins: Vec<HeaderValue> = state
            .config
            .cors_allowed_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(origins))
            .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
            .allow_headers(AllowHeaders::any())
    };

    let admin_cors = if state.config.cors_allowed_origins.is_empty() {
        // Strict same-origin by default for admin routes
        CorsLayer::new()
            .allow_methods(AllowMethods::list([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
            ]))
            .allow_credentials(true)
    } else {
        let origins: Vec<HeaderValue> = state
            .config
            .cors_allowed_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(origins))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers(AllowHeaders::any())
            .allow_credentials(true)
    };

    let proxy_routes = Router::new()
        .route("/v1/models", get(handle_models))
        .route("/v1/{*path}", any(handle_proxy))
        .layer(DefaultBodyLimit::max(state.config.max_proxy_body_bytes))
        .layer(proxy_cors);

    let admin_routes = admin_router(state.clone())
        .layer(DefaultBodyLimit::max(state.config.max_admin_body_bytes))
        .layer(admin_cors);

    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/health", get(healthz))
        .merge(proxy_routes)
        .nest("/api/admin", admin_routes)
        .route("/api/{*path}", any(api_not_found))
        .fallback(serve_dashboard)
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            axum::http::header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
