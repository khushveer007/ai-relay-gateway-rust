use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

use ai_relay_gateway::background::spawn_background_services;
use ai_relay_gateway::config::{AppConfig, LogFormat};
use ai_relay_gateway::crypto::hash_password;
use ai_relay_gateway::db::{
    backup_sqlite_to, export_config_bundle, import_from_legacy_sqlite, init_pool,
    restore_config_bundle, rotate_encryption_key, ConfigBackupBundle,
};
use ai_relay_gateway::state::AppState;
use ai_relay_gateway::{build_router, db};

#[derive(Parser)]
#[command(
    name = "ai-relay-gateway",
    version,
    about = "Self-hosted high-performance AI Relay Gateway in Rust"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Start the HTTP gateway server, admin dashboard, and background workers (default).
    Serve,
    /// Generate an Argon2id PHC hash for ADMIN_PASSWORD_HASH.
    HashPassword {
        /// Password to hash (or omit to read from stdin).
        #[arg(long)]
        password: Option<String>,
    },
    /// Run database migrations explicitly and exit.
    Migrate {
        #[arg(long, env = "DATABASE_PATH", default_value = "./data/gateway.db")]
        database: PathBuf,
    },
    /// Rotate ENCRYPTION_KEY by re-encrypting all stored provider API keys atomically.
    RotateEncryptionKey {
        #[arg(long, env = "DATABASE_PATH", default_value = "./data/gateway.db")]
        database: PathBuf,
        #[arg(long)]
        old_key: String,
        #[arg(long)]
        new_key: String,
    },
    /// Create a consistent online SQLite or JSON configuration backup.
    Backup {
        #[arg(long, env = "DATABASE_PATH", default_value = "./data/gateway.db")]
        database: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// Export portable JSON config bundle instead of raw SQLite database file.
        #[arg(long)]
        json: bool,
    },
    /// Restore a JSON configuration bundle into the database.
    Restore {
        #[arg(long, env = "DATABASE_PATH", default_value = "./data/gateway.db")]
        database: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long, env = "ALLOW_PRIVATE_UPSTREAMS", default_value_t = false)]
        allow_private_upstreams: bool,
    },
    /// Import configuration from a legacy Cloudflare D1 SQLite database export.
    ImportLegacy {
        #[arg(long, env = "DATABASE_PATH", default_value = "./data/gateway.db")]
        database: PathBuf,
        /// Path to the legacy SQLite file (e.g. from wrangler d1 export imported to sqlite).
        #[arg(long)]
        legacy_db: PathBuf,
        /// Optional old ENCRYPTION_KEY if rotating secrets during migration.
        #[arg(long)]
        legacy_encryption_key: Option<String>,
        #[arg(long, env = "ENCRYPTION_KEY")]
        encryption_key: String,
        #[arg(long, env = "ALLOW_PRIVATE_UPSTREAMS", default_value_t = false)]
        allow_private_upstreams: bool,
    },
}

fn init_tracing(format: LogFormat) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,ai_relay_gateway=info,tower_http=info,sqlx=warn"));
    match format {
        LogFormat::Json => {
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().json())
                .init();
        }
        LogFormat::Pretty => {
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt::layer().compact())
                .init();
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();

    match cli.command.unwrap_or(Command::Serve) {
        Command::HashPassword { password } => {
            let pw = match password {
                Some(p) => p,
                None => {
                    let mut buf = String::new();
                    std::io::stdin()
                        .read_line(&mut buf)
                        .context("failed to read password from stdin")?;
                    buf.trim_end_matches(&['\r', '\n'][..]).to_string()
                }
            };
            if pw.len() < 8 {
                anyhow::bail!("password must be at least 8 characters");
            }
            let hash = hash_password(&pw)?;
            println!("{hash}");
            Ok(())
        }
        Command::Migrate { database } => {
            init_tracing(LogFormat::Pretty);
            let pool = init_pool(&database, 2).await?;
            db::run_migrations(&pool).await?;
            println!("Migrations applied cleanly to {}", database.display());
            Ok(())
        }
        Command::RotateEncryptionKey {
            database,
            old_key,
            new_key,
        } => {
            init_tracing(LogFormat::Pretty);
            let pool = init_pool(&database, 2).await?;
            let count = rotate_encryption_key(&pool, &old_key, &new_key).await?;
            println!("Successfully re-encrypted {count} provider keys.");
            Ok(())
        }
        Command::Backup {
            database,
            output,
            json,
        } => {
            init_tracing(LogFormat::Pretty);
            let pool = init_pool(&database, 2).await?;
            if json {
                let bundle = export_config_bundle(&pool).await?;
                let data = serde_json::to_string_pretty(&bundle)?;
                tokio::fs::write(&output, data).await?;
            } else {
                backup_sqlite_to(&pool, &output).await?;
            }
            println!("Backup written to {}", output.display());
            Ok(())
        }
        Command::Restore {
            database,
            input,
            allow_private_upstreams,
        } => {
            init_tracing(LogFormat::Pretty);
            let pool = init_pool(&database, 2).await?;
            let raw = tokio::fs::read_to_string(&input).await?;
            let bundle: ConfigBackupBundle = serde_json::from_str(&raw)?;
            restore_config_bundle(&pool, &bundle, allow_private_upstreams).await?;
            println!(
                "Restored {} providers and {} routes from {}",
                bundle.providers.len(),
                bundle.routes.len(),
                input.display()
            );
            Ok(())
        }
        Command::ImportLegacy {
            database,
            legacy_db,
            legacy_encryption_key,
            encryption_key,
            allow_private_upstreams,
        } => {
            init_tracing(LogFormat::Pretty);
            let pool = init_pool(&database, 2).await?;
            let (providers, keys, routes) = import_from_legacy_sqlite(
                &pool,
                &legacy_db,
                legacy_encryption_key.as_deref(),
                &encryption_key,
                allow_private_upstreams,
            )
            .await?;
            println!(
                "Imported {providers} providers, {keys} API keys, and {routes} routes from legacy database."
            );
            Ok(())
        }
        Command::Serve => {
            let cfg = AppConfig::from_env()?;
            init_tracing(cfg.log_format);
            let bind_addr = cfg.bind_addr;
            let shutdown_grace = Duration::from_secs(cfg.shutdown_grace_secs);

            let pool = init_pool(&cfg.database_path, cfg.db_max_connections).await?;
            let (state, log_rx) = AppState::new(cfg, pool).await?;
            let workers = spawn_background_services(state.clone(), log_rx);

            let app = build_router(state.clone());
            let listener = tokio::net::TcpListener::bind(bind_addr)
                .await
                .with_context(|| format!("failed to bind TCP listener on {bind_addr}"))?;

            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                addr = %bind_addr,
                "AI Relay Gateway listening"
            );

            let shutdown_token = state.shutdown.clone();
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal(shutdown_token.clone()))
                .await?;

            tracing::info!("HTTP server stopped; draining background workers");
            shutdown_token.cancel();

            let drain = async {
                for handle in workers {
                    let _ = handle.await;
                }
            };
            let _ = tokio::time::timeout(shutdown_grace, drain).await;
            state.db.close().await;
            tracing::info!("Shutdown complete");
            Ok(())
        }
    }
}

async fn shutdown_signal(token: tokio_util::sync::CancellationToken) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received SIGINT"),
        _ = terminate => tracing::info!("received SIGTERM"),
        _ = token.cancelled() => {}
    }
}
