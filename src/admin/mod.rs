// Typed JSON bodies and query parameters share the same extractor requirements.
macro_rules! input {
    ($name:ident { $($fields:tt)* }) => {
        #[derive(Debug, Deserialize)]
        struct $name { $($fields)* }
    };
}
macro_rules! reject_if {
    ($condition:expr, $message:expr) => {
        if $condition {
            return Err(AdminError::bad($message));
        }
    };
}
pub mod ops;
pub mod prices;
pub mod providers;
pub mod routing;

use crate::crypto::{constant_time_eq, random_hex_token, sha256_hex, verify_password};
use crate::db::models::AdminSession;
use crate::db::{bump_config_version, create_admin_session, delete_admin_session, get_admin_session, record_audit};
use crate::state::AppState;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, COOKIE, SET_COOKIE, USER_AGENT};
use axum::http::{request::Parts, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Sqlite, SqlitePool, Transaction};
const SESSION_COOKIE_NAME: &str = "gw_session";
const MAX_LOGIN_FAILS: u32 = 10;
const ADMIN_MUTATION_RPM: u32 = 120;
fields! { #[derive(Debug)] AdminError { status: StatusCode, message: String, }}
impl AdminError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
    pub fn bad(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, msg)
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, msg)
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, msg)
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
type JsonResult = AdminResult<Json<Value>>;
fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}
/// Capture only the client address needed for successful admin audit entries.
struct Audit {
    db: SqlitePool,
    ip: String,
}
impl FromRequestParts<AppState> for Audit {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        Ok(Self { db: state.db.clone(), ip: extract_client_ip(&parts.headers, state.config.trust_proxy_headers) })
    }
}
impl Audit {
    async fn log(&self, action: &str, target: &str, id: Option<i64>, summary: &str) {
        let id = id.map(|id| id.to_string());
        record_audit(&self.db, Some(&self.ip), action, Some(target), id.as_deref(), summary, "ok").await;
    }
}
async fn commit_config(state: &AppState, mut tx: Transaction<'_, Sqlite>) -> AdminResult<()> {
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(())
}
async fn delete_config(state: &AppState, id: i64, statements: &[&str]) -> AdminResult<()> {
    let mut tx = state.db.begin().await?;
    for statement in statements {
        sqlx::query(statement).bind(id).execute(&mut *tx).await?;
    }
    commit_config(state, tx).await
}
fn nonempty(s: &str) -> Option<&str> {
    let s = s.trim();
    (!s.is_empty()).then_some(s)
}
/// Extract best-effort client IP for rate limiting and audit logging.
pub fn extract_client_ip(headers: &HeaderMap, trust_proxy: bool) -> String {
    if trust_proxy {
        let get = |name: &str| headers.get(name)?.to_str().ok();
        if let Some(ip) = get("x-forwarded-for").and_then(|v| v.split(',').next()).and_then(nonempty).or_else(|| get("x-real-ip").and_then(nonempty)) {
            return ip.to_owned();
        }
    }
    "local".to_string()
}
fn extract_session_cookie(headers: &HeaderMap) -> Option<&str> {
    headers.get(COOKIE)?.to_str().ok()?.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == SESSION_COOKIE_NAME && !value.is_empty()).then_some(value)
    })
}
fn build_session_cookie(token: &str, ttl_secs: u64, secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/api; Max-Age={ttl_secs}{secure_attr}")
}
fn with_session_cookie(body: Json<Value>, cookie: String) -> Response {
    let mut res = body.into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        res.headers_mut().insert(SET_COOKIE, val);
    }
    res
}
async fn audit_login(state: &AppState, ip: &str, summary: &str, status: &str) {
    record_audit(&state.db, Some(ip), "admin.login", None, None, summary, status).await;
}
input! { LoginRequest { password: String } }
async fn handle_login(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<LoginRequest>) -> Response {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    if state.login_limiter.is_blocked(&ip, MAX_LOGIN_FAILS) {
        audit_login(&state, &ip, "blocked by brute-force rate limit", "blocked").await;
        return AdminError::new(StatusCode::TOO_MANY_REQUESTS, "too many login attempts, try again later").into_response();
    }
    let hash = state.config.admin_password_hash.as_str().to_string();
    let password = body.password;
    let verified = tokio::task::spawn_blocking(move || verify_password(&password, &hash)).await.unwrap_or(false);
    if !verified {
        state.login_limiter.record_failure(&ip);
        audit_login(&state, &ip, "invalid password", "denied").await;
        return AdminError::new(StatusCode::UNAUTHORIZED, "wrong password").into_response();
    }
    state.login_limiter.clear_key(&ip);
    let raw_token = random_hex_token(32);
    let token_hash = sha256_hex(&raw_token);
    let csrf_token = random_hex_token(24);
    let ua = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
    if let Err(err) = create_admin_session(&state.db, &token_hash, &csrf_token, state.config.session_ttl_secs, Some(&ip), ua).await {
        tracing::error!(error = %err, "failed to create admin session");
        return AdminError::internal("failed to create session").into_response();
    }
    audit_login(&state, &ip, "admin signed in", "ok").await;
    with_session_cookie(Json(json!({ "ok": true, "csrf_token": csrf_token })), build_session_cookie(&raw_token, state.config.session_ttl_secs, state.config.cookie_secure))
}

async fn handle_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    if let Some(raw_token) = extract_session_cookie(&headers) {
        let _ = delete_admin_session(&state.db, &sha256_hex(raw_token)).await;
    }
    record_audit(&state.db, Some(&ip), "admin.logout", None, None, "admin signed out", "ok").await;
    with_session_cookie(ok(), build_session_cookie("", 0, state.config.cookie_secure))
}
async fn handle_session(req: Request) -> impl IntoResponse {
    let csrf = req.extensions().get::<AdminSession>().map(|s| s.csrf_token.clone()).unwrap_or_default();
    Json(json!({ "ok": true, "csrf_token": csrf }))
}
/// Admin authentication, CSRF, and mutation rate-limit middleware.
async fn require_admin(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let unauthorized = || AdminError::new(StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    let Some(raw_token) = extract_session_cookie(req.headers()) else { return unauthorized() };
    let Ok(Some(session)) = get_admin_session(&state.db, &sha256_hex(raw_token)).await else { return unauthorized() };
    let method = req.method().clone();
    if method != Method::GET && method != Method::HEAD {
        // Rate-limit mutating admin calls per session
        if !state.admin_mutation_limiter.check_and_record(&session.token_hash, ADMIN_MUTATION_RPM) {
            return AdminError::new(StatusCode::TOO_MANY_REQUESTS, "admin mutation rate limit exceeded").into_response();
        }
        // Require JSON Content-Type (blocks simple HTML form CSRF)
        let ct = req.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        if !ct.to_ascii_lowercase().contains("application/json") {
            return AdminError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "content-type must be application/json").into_response();
        }
        // Verify session-bound CSRF token header
        let csrf_hdr = req.headers().get("x-csrf-token").and_then(|v| v.to_str().ok()).unwrap_or("");
        if !constant_time_eq(csrf_hdr, &session.csrf_token) {
            return AdminError::new(StatusCode::FORBIDDEN, "missing or invalid CSRF token").into_response();
        }
    }
    req.extensions_mut().insert(session);
    next.run(req).await
}
async fn no_store_header(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    res.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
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
    Router::new().route("/login", post(handle_login)).route("/logout", post(handle_logout)).merge(protected).layer(middleware::from_fn(no_store_header))
}
