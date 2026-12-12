use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use zeroize::Zeroizing;

const DEFAULT_MAX_PROXY_BODY_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub allow_public_bind: bool,
    pub database_path: PathBuf,
    pub db_max_connections: u32,
    pub encryption_key: Zeroizing<String>,
    pub admin_password_hash: Zeroizing<String>,
    pub session_ttl_secs: u64,
    pub cookie_secure: bool,
    pub trust_proxy_headers: bool,
    pub allow_private_upstreams: bool,
    pub max_proxy_body_bytes: usize,
    pub max_admin_body_bytes: usize,
    pub cors_allowed_origins: Vec<String>,
    pub log_format: LogFormat,
    pub shutdown_grace_secs: u64,
    pub background_workers_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

impl AppConfig {
    /// Load configuration from environment variables with secure defaults.
    pub fn from_env() -> Result<Self> {
        let host = std::env::var("GATEWAY_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port: u16 = std::env::var("GATEWAY_PORT")
            .unwrap_or_else(|_| "8080".to_string())
            .parse()
            .context("GATEWAY_PORT must be a valid TCP port (1-65535)")?;
        let ip: IpAddr = host
            .parse()
            .with_context(|| format!("GATEWAY_HOST '{host}' is not a valid IP address"))?;
        let bind_addr = SocketAddr::new(ip, port);

        let allow_public_bind = env_bool("ALLOW_PUBLIC_BIND", false);
        let database_path = PathBuf::from(
            std::env::var("DATABASE_PATH").unwrap_or_else(|_| "./data/gateway.db".to_string()),
        );
        let db_max_connections: u32 = env_parse("DB_MAX_CONNECTIONS", 16)?;

        let encryption_key = std::env::var("ENCRYPTION_KEY")
            .unwrap_or_default()
            .trim()
            .to_string();
        if encryption_key.len() < 16 {
            bail!(
                "ENCRYPTION_KEY must be configured and at least 16 characters long (generate with: openssl rand -base64 32)"
            );
        }

        let admin_password_hash = if let Ok(hash) = std::env::var("ADMIN_PASSWORD_HASH") {
            let trimmed = hash.trim().to_string();
            if !trimmed.starts_with("$argon2id$") {
                bail!("ADMIN_PASSWORD_HASH must be a valid Argon2id PHC string (generate with: ai-relay-gateway hash-password)");
            }
            trimmed
        } else if let Ok(plain) = std::env::var("ADMIN_PASSWORD") {
            let trimmed = plain.trim();
            if trimmed.len() < 8 {
                bail!("ADMIN_PASSWORD must be at least 8 characters long (prefer setting ADMIN_PASSWORD_HASH instead)");
            }
            tracing::warn!(
                "ADMIN_PASSWORD is set in plaintext; hashing with Argon2id in memory. For production, set ADMIN_PASSWORD_HASH instead."
            );
            crate::crypto::hash_password(trimmed)?
        } else {
            bail!(
                "ADMIN_PASSWORD_HASH (or ADMIN_PASSWORD) must be configured before starting the gateway"
            );
        };

        if !bind_addr.ip().is_loopback() && !allow_public_bind {
            bail!(
                "Refusing to bind publicly to {} without ALLOW_PUBLIC_BIND=true. Set GATEWAY_HOST=127.0.0.1 behind a reverse proxy or explicitly set ALLOW_PUBLIC_BIND=true.",
                bind_addr
            );
        }

        let session_ttl_secs = env_parse("SESSION_TTL_SECS", 7 * 24 * 3600)?;
        let cookie_secure = env_bool("COOKIE_SECURE", !bind_addr.ip().is_loopback());
        let trust_proxy_headers = env_bool("TRUST_PROXY_HEADERS", true);
        let allow_private_upstreams = env_bool("ALLOW_PRIVATE_UPSTREAMS", false);
        let max_proxy_body_bytes = env_parse("MAX_PROXY_BODY_BYTES", DEFAULT_MAX_PROXY_BODY_BYTES)?;
        let max_admin_body_bytes = env_parse("MAX_ADMIN_BODY_BYTES", 2 * 1024 * 1024)?;
        let cors_allowed_origins = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let log_format = match std::env::var("LOG_FORMAT")
            .unwrap_or_else(|_| "pretty".to_string())
            .to_lowercase()
            .as_str()
        {
            "json" => LogFormat::Json,
            _ => LogFormat::Pretty,
        };
        let shutdown_grace_secs = env_parse("SHUTDOWN_GRACE_SECS", 30)?;

        Ok(Self {
            bind_addr,
            allow_public_bind,
            database_path,
            db_max_connections: db_max_connections.clamp(2, 64),
            encryption_key: Zeroizing::new(encryption_key),
            admin_password_hash: Zeroizing::new(admin_password_hash),
            session_ttl_secs,
            cookie_secure,
            trust_proxy_headers,
            allow_private_upstreams,
            max_proxy_body_bytes,
            max_admin_body_bytes,
            cors_allowed_origins,
            log_format,
            shutdown_grace_secs,
            background_workers_enabled: true,
        })
    }

    /// Build a configuration tailored for deterministic integration tests.
    pub fn for_test(
        database_path: PathBuf,
        encryption_key: impl Into<String>,
        admin_password_hash: impl Into<String>,
    ) -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().expect("valid test addr"),
            allow_public_bind: false,
            database_path,
            db_max_connections: 8,
            encryption_key: Zeroizing::new(encryption_key.into()),
            admin_password_hash: Zeroizing::new(admin_password_hash.into()),
            session_ttl_secs: 3600,
            cookie_secure: false,
            trust_proxy_headers: true,
            allow_private_upstreams: true,
            max_proxy_body_bytes: DEFAULT_MAX_PROXY_BODY_BYTES,
            max_admin_body_bytes: 2 * 1024 * 1024,
            cors_allowed_origins: vec![],
            log_format: LogFormat::Pretty,
            shutdown_grace_secs: 5,
            background_workers_enabled: false,
        }
    }
}

fn env_bool(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) => matches!(
            v.trim().to_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => default,
    }
}

fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => v
            .trim()
            .parse::<T>()
            .with_context(|| format!("invalid value for environment variable {name}")),
        _ => Ok(default),
    }
}
