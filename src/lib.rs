// Keep JSON, SQLite and admin validation spellings in a single declaration.
// Only the database readers for key status and rule origin accept unknown values.
macro_rules! string_enum {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? } $(default $fallback:ident)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $(#[serde(rename = $label)] $variant),+
        }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
            fn from_label(label: &str) -> Option<Self> {
                match label {
                    $($label => Some(Self::$variant),)+
                    _ => None,
                }
            }
            string_enum!(@parse $($fallback)?);
        }
    };
    (@parse) => {
        pub fn parse(label: &str) -> Option<Self> {
            Self::from_label(label)
        }
    };
    (@parse $fallback:ident) => {
        pub fn parse(label: &str) -> Self {
            Self::from_label(label).unwrap_or(Self::$fallback)
        }
    };
}

// Each public record has a typed field list. Only opt into the listed traits, in particular for secret-bearing state.
macro_rules! fields {
    ($(#[$attr:meta])* $name:ident { $($(#[$field_attr:meta])* $field:ident: $ty:ty),+ $(,)? }) => {
        $(#[$attr])* pub struct $name { $($(#[$field_attr])* pub $field: $ty),+ }
    };
}
// Serialized records have identical visibility and serialization conventions. Field attributes still control redaction, wire types and legacy defaults.
macro_rules! record {
    ($name:ident $([$($derive:path),+])? { $($(#[$attr:meta])* $field:ident: $ty:ty),+ $(,)? }) => {
        fields! { #[derive(Debug, Clone, serde::Serialize, serde::Deserialize $(, $($derive),+)?)]
            $name { $($(#[$attr])* $field: $ty),+ }
        }
    };
}
// Use each field name as its SQLite column unless the value needs conversion.
macro_rules! row {
    ($row:ident => $record:ident { $($field:ident),+ $(,)? } $(with { $($other:ident $(: $value:expr)?),* $(,)? })?) => {
        $record { $($field: $row.get(stringify!($field)),)+ $($($other $(: $value)?,)*)? }
    };
}
// Keep bound arguments next to their SQL in the same order as its placeholders.
macro_rules! bound_query {
    ($sql:expr; $($value:expr),+ $(,)?) => { sqlx::query($sql)$(.bind($value))+ };
}
macro_rules! execute {
    ($executor:expr, $sql:expr; $($value:expr),+ $(,)?) => { bound_query!($sql; $($value),+).execute($executor) };
}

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
use crate::admin::admin_router;
use crate::db::models::now_ms;
use crate::proxy::forward::{handle_models, handle_proxy};
use crate::state::AppState;
use crate::static_assets::serve_dashboard;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{any, get};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::{AllowHeaders, AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "uptime_s": state.runtime.started_at.elapsed().as_secs(),
        "ts": now_ms()}))
}
async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    let db_ok = sqlx::query_scalar::<_, i64>("SELECT 1").fetch_one(&state.db).await.is_ok();
    if !db_ok {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "ok": false, "error": "database unavailable" })));
    }
    let cfg = state.runtime.config.load();
    (StatusCode::OK, Json(json!({"ok": true, "config_version": cfg.version, "providers": cfg.providers.len()})))
}
async fn api_not_found() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
}
/// Build the complete Axum router with proxy, admin API, operational probes, security headers, and embedded SPA.
pub fn build_router(state: AppState) -> Router {
    let mut admin_cors = CorsLayer::new().allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE]).allow_credentials(true);
    let mut proxy_cors = CorsLayer::new().allow_methods([Method::GET, Method::POST, Method::OPTIONS]).allow_headers(AllowHeaders::any());
    if state.config.cors_allowed_origins.is_empty() {
        proxy_cors = proxy_cors.allow_origin(AllowOrigin::any());
    } else {
        let origins = AllowOrigin::list(state.config.cors_allowed_origins.iter().filter_map(|o| HeaderValue::from_str(o).ok()));
        proxy_cors = proxy_cors.allow_origin(origins.clone());
        admin_cors = admin_cors.allow_origin(origins).allow_headers(AllowHeaders::any());
    }
    let proxy_routes = Router::new()
        .route("/v1/models", get(handle_models))
        .route("/v1/{*path}", any(handle_proxy))
        .layer(DefaultBodyLimit::max(state.config.max_proxy_body_bytes))
        .layer(proxy_cors);
    let admin_routes = admin_router(state.clone()).layer(DefaultBodyLimit::max(state.config.max_admin_body_bytes)).layer(admin_cors);
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/health", get(healthz))
        .merge(proxy_routes)
        .nest("/api/admin", admin_routes)
        .route("/api/{*path}", any(api_not_found))
        .fallback(serve_dashboard)
        .layer(SetResponseHeaderLayer::if_not_present(axum::http::header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(axum::http::header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")))
        .layer(SetResponseHeaderLayer::if_not_present(axum::http::header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin")))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
