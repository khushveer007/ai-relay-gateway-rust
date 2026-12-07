use std::collections::HashSet;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::admin::{extract_client_ip, AdminError, AdminResult};
use crate::background::sync_pricing_catalog;
use crate::db::{bump_config_version, parse_price_row, record_audit};
use crate::domain::pricing::{
    resolve_price, valid_model_name, PriceTier, RateFields, TierState, MAX_RATE_PICO,
};
use crate::state::AppState;

const PAGE_LIMIT: i64 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/prices", get(list_prices))
        .route(
            "/prices/models",
            get(list_price_models).post(list_price_models_post),
        )
        .route("/prices/import", post(import_prices))
        .route("/prices/sync", post(sync_prices))
        .route("/prices/override", put(override_price))
        .route("/prices/alias", put(pin_alias))
}

#[derive(Debug, Deserialize)]
struct CursorQuery {
    after: Option<String>,
}

async fn list_prices(
    State(state): State<AppState>,
    Query(q): Query<CursorQuery>,
) -> AdminResult<impl IntoResponse> {
    let after = q.after.unwrap_or_default();
    let cfg = state.runtime.config.load_full();
    let rows = sqlx::query(
        "SELECT * FROM model_prices WHERE model > ? ORDER BY model COLLATE BINARY LIMIT ?",
    )
    .bind(&after)
    .bind(PAGE_LIMIT + 1)
    .fetch_all(&state.db)
    .await?;

    let has_more = rows.len() > PAGE_LIMIT as usize;
    let prices: Vec<Value> = rows
        .iter()
        .take(PAGE_LIMIT as usize)
        .map(|r| {
            let p = parse_price_row(r);
            let eff_base = RateFields::merge(&p.catalog_base, &p.override_base);
            let eff_tier_rates = if p.catalog_tier.state == TierState::Supported {
                RateFields::merge(&p.catalog_tier.rates, &p.override_tier)
            } else {
                p.catalog_tier.rates.clone()
            };
            json!({
                "model": p.model,
                "catalog_imported": p.catalog_imported,
                "catalog_base": p.catalog_base,
                "override_base": p.override_base,
                "effective_base": eff_base,
                "catalog_tier": p.catalog_tier,
                "override_tier": p.override_tier,
                "effective_tier": {
                    "state": p.catalog_tier.state,
                    "threshold_tokens": p.catalog_tier.threshold_tokens,
                    "rates": eff_tier_rates
                }
            })
        })
        .collect();

    let next_after = if has_more {
        prices
            .last()
            .and_then(|v| v.get("model").and_then(|m| m.as_str()).map(str::to_string))
    } else {
        None
    };

    let synced_at: Option<i64> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_synced_at'")
            .fetch_optional(&state.db)
            .await?
            .and_then(|v: String| v.parse::<i64>().ok());
    let sync_source: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_sync_source'")
            .fetch_optional(&state.db)
            .await?;

    Ok(Json(json!({
        "prices": prices,
        "next_after": next_after,
        "version": cfg.version,
        "synced_at": synced_at,
        "sync_source": sync_source
    })))
}

async fn query_price_models(state: &AppState, after: &str) -> AdminResult<Value> {
    let cfg = state.runtime.config.load_full();
    let rows = sqlx::query(
        "SELECT DISTINCT upstream_model AS model FROM request_logs
           WHERE upstream_model IS NOT NULL AND upstream_model <> '' AND upstream_model COLLATE BINARY > ?1
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(models) THEN models ELSE '[]' END)
           WHERE json_each.type = 'text' AND value COLLATE BINARY > ?1
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(model_map) THEN model_map ELSE '{}' END)
           WHERE json_each.type = 'text' AND value COLLATE BINARY > ?1
         UNION SELECT upstream_model FROM model_price_aliases WHERE upstream_model COLLATE BINARY > ?1
         UNION SELECT priced_model FROM model_price_aliases WHERE priced_model COLLATE BINARY > ?1
         ORDER BY model COLLATE BINARY LIMIT ?2",
    )
    .bind(after)
    .bind(PAGE_LIMIT + 1)
    .fetch_all(&state.db)
    .await?;

    let has_more = rows.len() > PAGE_LIMIT as usize;
    let models: Vec<Value> = rows
        .iter()
        .take(PAGE_LIMIT as usize)
        .map(|r| {
            let upstream_model: String = r.get("model");
            let res = resolve_price(&cfg.prices, Some(&upstream_model));
            json!({
                "upstream_model": upstream_model,
                "priced_model": res.priced_model,
                "match_type": res.match_type,
                "candidates": res.candidates
            })
        })
        .collect();
    let next_after = if has_more {
        models.last().and_then(|v| {
            v.get("upstream_model")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
    } else {
        None
    };

    Ok(json!({
        "models": models,
        "next_after": next_after,
        "version": cfg.version
    }))
}

async fn list_price_models(
    State(state): State<AppState>,
    Query(q): Query<CursorQuery>,
) -> AdminResult<impl IntoResponse> {
    let val = query_price_models(&state, q.after.as_deref().unwrap_or("")).await?;
    Ok(Json(val))
}

async fn list_price_models_post(
    State(state): State<AppState>,
    Json(body): Json<CursorQuery>,
) -> AdminResult<impl IntoResponse> {
    let val = query_price_models(&state, body.after.as_deref().unwrap_or("")).await?;
    Ok(Json(val))
}

fn validate_rate_val(v: Option<i64>, field: &str) -> AdminResult<()> {
    if let Some(n) = v {
        if !(0..=MAX_RATE_PICO).contains(&n) {
            return Err(AdminError::bad(format!("invalid {field} rate")));
        }
    }
    Ok(())
}

fn validate_rates(r: &RateFields) -> AdminResult<()> {
    validate_rate_val(r.input, "input")?;
    validate_rate_val(r.output, "output")?;
    validate_rate_val(r.cache_read, "cache_read")?;
    validate_rate_val(r.cache_write, "cache_write")?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct ImportPriceItem {
    model: String,
    base: RateFields,
    #[serde(default)]
    tier: PriceTier,
}

#[derive(Debug, Deserialize)]
struct ImportPricesBody {
    prices: Vec<ImportPriceItem>,
}

async fn import_prices(
    State(state): State<AppState>,
    Json(body): Json<ImportPricesBody>,
) -> AdminResult<impl IntoResponse> {
    if body.prices.len() > 512 {
        return Err(AdminError {
            status: axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            message: "Price import exceeds 512 models.".to_string(),
        });
    }
    let mut names = HashSet::new();
    for item in &body.prices {
        if !valid_model_name(&item.model) {
            return Err(AdminError::bad(format!(
                "invalid model name: {}",
                item.model
            )));
        }
        if !names.insert(item.model.clone()) {
            return Err(AdminError::bad("Price import contains a duplicate model."));
        }
        validate_rates(&item.base)?;
        validate_rates(&item.tier.rates)?;
    }

    let mut tx = state.db.begin().await?;
    for item in &body.prices {
        sqlx::query(
            "INSERT INTO model_prices (model, catalog_base, catalog_tier, catalog_imported)
             VALUES (?, ?, ?, 1)
             ON CONFLICT(model) DO UPDATE SET
               catalog_base = excluded.catalog_base,
               catalog_tier = excluded.catalog_tier,
               catalog_imported = 1",
        )
        .bind(&item.model)
        .bind(serde_json::to_string(&item.base).unwrap())
        .bind(serde_json::to_string(&item.tier).unwrap())
        .execute(&mut *tx)
        .await?;
    }
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct SyncPricesBody {
    source: Option<String>,
    include_popular: Option<bool>,
}

async fn sync_prices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SyncPricesBody>,
) -> AdminResult<impl IntoResponse> {
    let ip = extract_client_ip(&headers, state.config.trust_proxy_headers);
    let source = body.source.as_deref().unwrap_or("litellm");
    let include_popular = body.include_popular.unwrap_or(true);
    let report = sync_pricing_catalog(&state, source, include_popular)
        .await
        .map_err(|e| AdminError {
            status: axum::http::StatusCode::BAD_GATEWAY,
            message: e.to_string(),
        })?;
    record_audit(
        &state.db,
        Some(&ip),
        "prices.sync",
        Some("model_prices"),
        None,
        &format!(
            "synced {} model prices from {} catalog",
            report.synced, report.source
        ),
        "ok",
    )
    .await;
    Ok(Json(report))
}

#[derive(Debug, Deserialize)]
struct OverridePriceBody {
    model: String,
    base: Option<RateFields>,
    tier: Option<RateFields>,
}

async fn override_price(
    State(state): State<AppState>,
    Json(body): Json<OverridePriceBody>,
) -> AdminResult<impl IntoResponse> {
    if !valid_model_name(&body.model) {
        return Err(AdminError::bad("invalid model name"));
    }
    let base = body.base.unwrap_or_default();
    let tier = body.tier.unwrap_or_default();
    validate_rates(&base)?;
    validate_rates(&tier)?;

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO model_prices (model, override_base, override_tier)
         VALUES (?, ?, ?)
         ON CONFLICT(model) DO UPDATE SET
           override_base = excluded.override_base,
           override_tier = excluded.override_tier",
    )
    .bind(&body.model)
    .bind(serde_json::to_string(&base).unwrap())
    .bind(serde_json::to_string(&tier).unwrap())
    .execute(&mut *tx)
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct AliasBody {
    upstream_model: String,
    priced_model: String,
}

async fn pin_alias(
    State(state): State<AppState>,
    Json(body): Json<AliasBody>,
) -> AdminResult<impl IntoResponse> {
    if !valid_model_name(&body.upstream_model) || !valid_model_name(&body.priced_model) {
        return Err(AdminError::bad("invalid model name"));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO model_price_aliases (upstream_model, priced_model)
         VALUES (?, ?)
         ON CONFLICT(upstream_model) DO UPDATE SET priced_model = excluded.priced_model",
    )
    .bind(&body.upstream_model)
    .bind(&body.priced_model)
    .execute(&mut *tx)
    .await?;
    bump_config_version(&mut tx).await?;
    tx.commit().await?;
    state.reload_config().await?;
    Ok(Json(json!({ "ok": true })))
}
