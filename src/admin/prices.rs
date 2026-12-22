use super::{commit_config, ok, AdminError, AdminResult, Audit, JsonResult};
use crate::background::sync_pricing_catalog;
use crate::db::parse_price_row;
use crate::domain::pricing::{resolve_price, valid_model_name, PriceTier, RateFields, MAX_RATE_PICO};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashSet;
const PAGE_LIMIT: i64 = 50;
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/prices", get(list_prices))
        .route("/prices/models", get(list_price_models).post(list_price_models_post))
        .route("/prices/import", post(import_prices))
        .route("/prices/sync", post(sync_prices))
        .route("/prices/override", put(override_price))
        .route("/prices/alias", put(pin_alias))
}
input! { CursorQuery { after: Option<String> } }
async fn list_prices(State(state): State<AppState>, Query(q): Query<CursorQuery>) -> JsonResult {
    let after = q.after.unwrap_or_default();
    let cfg = state.runtime.config.load_full();
    let rows = bound_query!("SELECT * FROM model_prices WHERE model > ? ORDER BY model COLLATE BINARY LIMIT ?";
        &after, PAGE_LIMIT + 1,
    )
    .fetch_all(&state.db)
    .await?;
    let has_more = rows.len() > PAGE_LIMIT as usize;
    let prices: Vec<Value> = rows
        .iter()
        .take(PAGE_LIMIT as usize)
        .map(|r| {
            let p = parse_price_row(r);
            let effective = p.effective();
            let mut price = json!(p);
            price["effective_base"] = json!(effective.base);
            price["effective_tier"] = json!(effective.tier);
            price
        })
        .collect();
    let next_after = has_more.then(|| &prices[PAGE_LIMIT as usize - 1]["model"]);
    let synced_at: Option<i64> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_synced_at'").fetch_optional(&state.db).await?.and_then(|v: String| v.parse::<i64>().ok());
    let sync_source: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'prices_sync_source'").fetch_optional(&state.db).await?;
    Ok(Json(json!({"prices": prices, "next_after": next_after, "version": cfg.version, "synced_at": synced_at,
        "sync_source": sync_source})))
}

async fn query_price_models(state: &AppState, after: &str) -> AdminResult<Value> {
    let cfg = state.runtime.config.load_full();
    let rows = bound_query!("SELECT DISTINCT upstream_model AS model FROM request_logs
           WHERE upstream_model IS NOT NULL AND upstream_model <> '' AND upstream_model COLLATE BINARY > ?1
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(models) THEN models ELSE '[]' END)
           WHERE json_each.type = 'text' AND value COLLATE BINARY > ?1
         UNION SELECT value FROM providers, json_each(CASE WHEN json_valid(model_map) THEN model_map ELSE '{}' END)
           WHERE json_each.type = 'text' AND value COLLATE BINARY > ?1
         UNION SELECT upstream_model FROM model_price_aliases WHERE upstream_model COLLATE BINARY > ?1
         UNION SELECT priced_model FROM model_price_aliases WHERE priced_model COLLATE BINARY > ?1
         ORDER BY model COLLATE BINARY LIMIT ?2";
        after, PAGE_LIMIT + 1,
    )
    .fetch_all(&state.db)
    .await?;
    let has_more = rows.len() > PAGE_LIMIT as usize;
    let models: Vec<Value> = rows
        .iter()
        .take(PAGE_LIMIT as usize)
        .map(|r| {
            let upstream_model: String = r.get("model");
            let res = resolve_price(&cfg.prices, Some(&upstream_model));
            json!({"upstream_model": upstream_model, "priced_model": res.priced_model, "match_type": res.match_type,
                "candidates": res.candidates})
        })
        .collect();
    let next_after = has_more.then(|| &models[PAGE_LIMIT as usize - 1]["upstream_model"]);
    Ok(json!({"models": models, "next_after": next_after, "version": cfg.version}))
}
async fn list_price_models(State(state): State<AppState>, Query(q): Query<CursorQuery>) -> JsonResult {
    let val = query_price_models(&state, q.after.as_deref().unwrap_or("")).await?;
    Ok(Json(val))
}
async fn list_price_models_post(State(state): State<AppState>, Json(body): Json<CursorQuery>) -> JsonResult {
    let val = query_price_models(&state, body.after.as_deref().unwrap_or("")).await?;
    Ok(Json(val))
}
fn validate_rate_val(v: Option<i64>, field: &str) -> AdminResult<()> {
    if let Some(n) = v {
        reject_if!(!(0..=MAX_RATE_PICO).contains(&n), format!("invalid {field} rate"));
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
input! { ImportPriceItem { model: String, base: RateFields, #[serde(default)] tier: PriceTier } }
input! { ImportPricesBody { prices: Vec<ImportPriceItem> } }
async fn import_prices(State(state): State<AppState>, Json(body): Json<ImportPricesBody>) -> JsonResult {
    if body.prices.len() > 512 {
        return Err(AdminError { status: axum::http::StatusCode::PAYLOAD_TOO_LARGE, message: "Price import exceeds 512 models.".to_string() });
    }
    let mut names = HashSet::new();
    for item in &body.prices {
        reject_if!(!valid_model_name(&item.model), format!("invalid model name: {}", item.model));
        reject_if!(!names.insert(item.model.clone()), "Price import contains a duplicate model.");
        validate_rates(&item.base)?;
        validate_rates(&item.tier.rates)?;
    }
    let mut tx = state.db.begin().await?;
    for item in &body.prices {
        execute!(&mut *tx, "INSERT INTO model_prices (model, catalog_base, catalog_tier, catalog_imported)
             VALUES (?, ?, ?, 1)
             ON CONFLICT(model) DO UPDATE SET
               catalog_base = excluded.catalog_base,
               catalog_tier = excluded.catalog_tier,
               catalog_imported = 1";
            &item.model, serde_json::to_string(&item.base).unwrap(), serde_json::to_string(&item.tier).unwrap()
        )
        .await?;
    }
    commit_config(&state, tx).await?;
    Ok(ok())
}
input! { SyncPricesBody { source: Option<String>, include_popular: Option<bool> } }
async fn sync_prices(State(state): State<AppState>, audit: Audit, Json(body): Json<SyncPricesBody>) -> AdminResult<impl IntoResponse> {
    let source = body.source.as_deref().unwrap_or("litellm");
    let include_popular = body.include_popular.unwrap_or(true);
    let report =
        sync_pricing_catalog(&state, source, include_popular).await.map_err(|e| AdminError { status: axum::http::StatusCode::BAD_GATEWAY, message: e.to_string() })?;
    audit.log("prices.sync", "model_prices", None, &format!("synced {} model prices from {} catalog", report.synced, report.source)).await;
    Ok(Json(report))
}
input! { OverridePriceBody { model: String, base: Option<RateFields>, tier: Option<RateFields> } }
async fn override_price(State(state): State<AppState>, Json(body): Json<OverridePriceBody>) -> JsonResult {
    reject_if!(!valid_model_name(&body.model), "invalid model name");
    let base = body.base.unwrap_or_default();
    let tier = body.tier.unwrap_or_default();
    validate_rates(&base)?;
    validate_rates(&tier)?;
    let mut tx = state.db.begin().await?;
    execute!(&mut *tx, "INSERT INTO model_prices (model, override_base, override_tier)
         VALUES (?, ?, ?)
         ON CONFLICT(model) DO UPDATE SET
           override_base = excluded.override_base,
           override_tier = excluded.override_tier";
        &body.model, serde_json::to_string(&base).unwrap(), serde_json::to_string(&tier).unwrap()
    )
    .await?;
    commit_config(&state, tx).await?;
    Ok(ok())
}
input! { AliasBody { upstream_model: String, priced_model: String } }
async fn pin_alias(State(state): State<AppState>, Json(body): Json<AliasBody>) -> JsonResult {
    reject_if!(!valid_model_name(&body.upstream_model) || !valid_model_name(&body.priced_model), "invalid model name");
    let mut tx = state.db.begin().await?;
    execute!(&mut *tx, "INSERT INTO model_price_aliases (upstream_model, priced_model)
         VALUES (?, ?)
         ON CONFLICT(upstream_model) DO UPDATE SET priced_model = excluded.priced_model";
        &body.upstream_model, &body.priced_model
    )
    .await?;
    commit_config(&state, tx).await?;
    Ok(ok())
}
