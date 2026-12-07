pub mod ops;
pub mod prices;
pub mod providers;
pub mod routing;

use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, COOKIE, SET_COOKIE, USER_AGENT};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::crypto::{constant_time_eq, random_hex_token, sha256_hex, verify_password};
use crate::db::models::AdminSession;
use crate::db::{create_admin_session, delete_admin_session, get_admin_session, record_audit};
use crate::state::AppState;

const SESSION_COOKIE_NAME: &str = "gw_session";
const MAX_LOGIN_FAILS: u32 = 10;
const ADMIN_MUTATION_RPM: u32 = 120;

#[derive(Debug)]
pub struct AdminError {
    pub status: StatusCode,
    pub message: String,
}

impl AdminError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: msg.into(),
        }
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
}

impl From<sqlx::Error> for AdminError {
    fn from(err: sqlx::Error) -> Self {
        let msg = err.to_string();
        if msg.contains("UNIQUE constraint failed") {
            return AdminError::conflict("a record with that name already exists");
        }
        if msg.contains("model_price_capacity") {
            return AdminError::conflict("The price table is full (600 models).");
        }
        if msg.contains("model_alias_capacity") {
            return AdminError::conflict("The alias table is full (1,024 aliases).");
        }
        tracing::error!(error = %err, "database error in admin handler");
        AdminError::internal("database operation failed")
    }
}

impl From<anyhow::Error> for AdminError {
    fn from(err: anyhow::Error) -> Self {
        tracing::error!(error = %err, "internal error in admin handler");
        AdminError::internal(err.to_string())
    }
}

impl IntoResponse for AdminError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

pub type AdminResult<T> = Result<T, AdminError>;

/// Extract best-effort client IP for rate limiting and audit logging.
pub fn extract_client_ip(headers: &HeaderMap, trust_proxy: bool) -> String {
    if trust_proxy {
        if let Some(v) = headers.get("x-forwarded-for").and_then(|h| h.to_str().ok()) {
            if let Some(first) = v.split(',').next().map(str::trim).filter(|s| !s.is_empty()) {
                return first.to_string();
            }
        }
        if let Some(v) = headers.get("x-real-ip").and_then(|h| h.to_str().ok()) {
            let t = v.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    "local".to_string()
}

fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&format!("{SESSION_COOKIE_NAME}=")) {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn build_session_cookie(token: &str, ttl_secs: u64, secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/api; Max-Age={ttl_secs}{secure_attr}"
    )
}

fn build_clear_cookie(secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/api; Max-Age=0{secure_attr}")
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    password: String,
}

async fn handle_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Response {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    if state.login_limiter.is_blocked(&ip, MAX_LOGIN_FAILS) {
        record_audit(
            &state.db,
            Some(&ip),
            "admin.login",
            None,
            None,
            "blocked by brute-force rate limit",
            "blocked",
        )
        .await;
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "too many login attempts, try again later" })),
        )
            .into_response();
    }

    let hash = state.config.admin_password_hash.as_str().to_string();
    let password = body.password;
    let verified = tokio::task::spawn_blocking(move || verify_password(&password, &hash))
        .await
        .unwrap_or(false);

    if !verified {
        state.login_limiter.record_failure(&ip);
        record_audit(
            &state.db,
            Some(&ip),
            "admin.login",
            None,
            None,
            "invalid password",
            "denied",
        )
        .await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "wrong password" })),
        )
            .into_response();
    }

    state.login_limiter.clear_key(&ip);
    let raw_token = random_hex_token(32);
    let token_hash = sha256_hex(&raw_token);
    let csrf_token = random_hex_token(24);
    let ua = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());

    if let Err(err) = create_admin_session(
        &state.db,
        &token_hash,
        &csrf_token,
        state.config.session_ttl_secs,
        Some(&ip),
        ua,
    )
    .await
    {
        tracing::error!(error = %err, "failed to create admin session");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "failed to create session" })),
        )
            .into_response();
    }

    record_audit(
        &state.db,
        Some(&ip),
        "admin.login",
        None,
        None,
        "admin signed in",
        "ok",
    )
    .await;

    let mut res = Json(json!({ "ok": true, "csrf_token": csrf_token })).into_response();
    if let Ok(val) = HeaderValue::from_str(&build_session_cookie(
        &raw_token,
        state.config.session_ttl_secs,
        state.config.cookie_secure,
    )) {
        res.headers_mut().insert(SET_COOKIE, val);
    }
    res
}

async fn handle_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    if let Some(raw_token) = extract_session_cookie(&headers) {
        let _ = delete_admin_session(&state.db, &sha256_hex(&raw_token)).await;
    }
    record_audit(
        &state.db,
        Some(&ip),
        "admin.logout",
        None,
        None,
        "admin signed out",
        "ok",
    )
    .await;
    let mut res = Json(json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&build_clear_cookie(state.config.cookie_secure)) {
        res.headers_mut().insert(SET_COOKIE, val);
    }
    res
}

async fn handle_session(req: Request) -> impl IntoResponse {
    let csrf = req
        .extensions()
        .get::<AdminSession>()
        .map(|s| s.csrf_token.clone())
        .unwrap_or_default();
    Json(json!({ "ok": true, "csrf_token": csrf }))
}

/// Admin authentication, CSRF, and mutation rate-limit middleware.
async fn require_admin(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let Some(raw_token) = extract_session_cookie(req.headers()) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response();
    };

    let token_hash = sha256_hex(&raw_token);
    let session = match get_admin_session(&state.db, &token_hash).await {
        Ok(Some(s)) => s,
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            )
                .into_response();
        }
    };

    let method = req.method().clone();
    if method != Method::GET && method != Method::HEAD {
        // Rate-limit mutating admin calls per session
        if !state
            .admin_mutation_limiter
            .check_and_record(&session.token_hash, ADMIN_MUTATION_RPM)
        {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "admin mutation rate limit exceeded" })),
            )
                .into_response();
        }

        // Require JSON Content-Type (blocks simple HTML form CSRF)
        let ct = req
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !ct.to_ascii_lowercase().contains("application/json") {
            return (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                Json(json!({ "error": "content-type must be application/json" })),
            )
                .into_response();
        }

        // Verify session-bound CSRF token header
        let csrf_hdr = req
            .headers()
            .get("x-csrf-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !constant_time_eq(csrf_hdr, &session.csrf_token) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "missing or invalid CSRF token" })),
            )
                .into_response();
        }
    }

    req.extensions_mut().insert(session);
    next.run(req).await
}

async fn no_store_header(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    res.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

pub fn admin_router(state: AppState) -> Router<AppState> {
    let protected = Router::new()
        .route("/session", get(handle_session))
        .merge(providers::router())
        .merge(routing::router())
        .merge(prices::router())
        .merge(ops::router())
        .route_layer(middleware::from_fn_with_state(state.clone(), require_admin));

    Router::new()
        .route("/login", post(handle_login))
        .route("/logout", post(handle_logout))
        .merge(protected)
        .layer(middleware::from_fn(no_store_header))
}
