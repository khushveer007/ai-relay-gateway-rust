use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;
pub const MAX_RATE_PICO: i64 = 1_000_000_000;
fields! { #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)] #[serde(default)] RateFields {
    input: Option<i64>, output: Option<i64>, cache_read: Option<i64>, cache_write: Option<i64>,
}}
impl RateFields {
    pub fn has_any(&self) -> bool {
        [self.input, self.output, self.cache_read, self.cache_write].iter().any(Option::is_some)
    }
    pub fn merge(catalog: &RateFields, overrides: &RateFields) -> RateFields {
        RateFields {
            input: overrides.input.or(catalog.input),
            output: overrides.output.or(catalog.output),
            cache_read: overrides.cache_read.or(catalog.cache_read),
            cache_write: overrides.cache_write.or(catalog.cache_write),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierState {
    #[default]
    Base,
    Supported,
    Unsupported,
}
fields! { #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)] #[serde(default)] PriceTier {
    state: TierState, threshold_tokens: Option<i64>, rates: RateFields,
}}
record! { PriceRecord {
    model: String, #[serde(default)] catalog_imported: bool, #[serde(default)] catalog_base: RateFields, #[serde(default)] override_base: RateFields,
    #[serde(default)] catalog_tier: PriceTier, #[serde(default)] override_tier: RateFields,
}}
record! { PriceAlias [sqlx::FromRow] { upstream_model: String, priced_model: String, }}
string_enum!(MatchType { Pinned => "pinned", Exact => "exact", Normalized => "normalized", Ambiguous => "ambiguous", None => "none" });
record! { PriceResolution { priced_model: Option<String>, match_type: MatchType, candidates: Vec<String>, }}
impl PriceResolution {
    pub fn unmatched() -> Self {
        Self { priced_model: None, match_type: MatchType::None, candidates: Vec::new() }
    }
}
fields! { #[derive(Debug, Clone)] EffectivePrice { model: String, catalog_imported: bool, base: RateFields, tier: PriceTier, }}
fields! { #[derive(Debug, Clone, Default)] PriceIndex {
    exact: HashMap<String, EffectivePrice>, pins: HashMap<String, String>, families: BTreeMap<String, Vec<String>>,
}}
fields! { #[derive(Debug, Clone, Default)] TokenUsage { input: Option<i64>, output: Option<i64>, cache: Option<i64>, cache_write: Option<i64>, }}
fields! { #[derive(Debug, Clone)] CapturedPrice {
    cost_nano_usd: Option<i64>, cost_reason: Option<String>, priced_model: Option<String>, price_match_type: MatchType,
    price_tier_threshold_tokens: Option<i64>, cache_read_savings_nano_usd: Option<i64>,
}}
static PROVIDER_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:anthropic|openai|azure|azure_ai|vertex_ai|vertex_ai_beta|gemini|google|bedrock|openrouter|deepseek|xai|mistral|cohere|groq|together_ai|fireworks_ai|perplexity|meta|amazon|moonshot|qwen|alibaba|huggingface)/)+").expect("valid provider_prefix_re")
});
static DATED_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-(?:[0-9]{8}|[0-9]{4}-[0-9]{2}-[0-9]{2})(-thinking)?$").expect("valid dated_suffix_re"));
static DOT_VERSION_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9])\.([0-9])").expect("valid dot_version_re"));
pub fn valid_model_name(model: &str) -> bool {
    !model.is_empty() && model.len() <= 512 && model.trim() == model && !model.chars().any(char::is_control)
}
impl PriceRecord {
    pub(crate) fn effective(&self) -> EffectivePrice {
        let base = RateFields::merge(&self.catalog_base, &self.override_base);
        let mut tier = self.catalog_tier.clone();
        if tier.state == TierState::Supported {
            tier.rates = RateFields::merge(&tier.rates, &self.override_tier);
        }
        EffectivePrice { model: self.model.clone(), catalog_imported: self.catalog_imported, base, tier }
    }
}
pub fn model_price_candidates(model: &str) -> Vec<String> {
    let unprefixed = PROVIDER_PREFIX_RE.replace(model, "").into_owned();
    let undated = DATED_SUFFIX_RE.replace(&unprefixed, "$1").into_owned();
    let standard = undated.strip_suffix("-thinking").unwrap_or(&undated).to_string();
    let family = DOT_VERSION_RE.replace_all(&standard, "$1-$2").into_owned();
    let mut out = Vec::with_capacity(5);
    for cand in [model.to_string(), unprefixed, undated, standard, family] {
        if !out.contains(&cand) {
            out.push(cand);
        }
    }
    out
}

pub fn build_price_index(prices: &[PriceRecord], aliases: &[PriceAlias]) -> PriceIndex {
    let mut families: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let exact: HashMap<_, _> =
        prices.iter().filter(|r| valid_model_name(&r.model)).map(PriceRecord::effective).filter(|row| row.base.has_any()).map(|row| (row.model.clone(), row)).collect();
    for name in exact.keys() {
        if let Some(family) = model_price_candidates(name).pop() {
            families.entry(family).or_default().push(name.clone());
        }
    }
    for group in families.values_mut() {
        group.sort();
    }
    let pins = aliases
        .iter()
        .filter(|a| valid_model_name(&a.upstream_model) && exact.get(&a.priced_model).is_some_and(|p| p.catalog_imported))
        .map(|a| (a.upstream_model.clone(), a.priced_model.clone()))
        .collect();
    PriceIndex { exact, pins, families }
}

pub fn resolve_price(index: &PriceIndex, model: Option<&str>) -> PriceResolution {
    let found = |name: &str, match_type| PriceResolution { priced_model: Some(name.into()), match_type, candidates: vec![] };
    let Some(model) = model else { return PriceResolution::unmatched() };
    if let Some(pinned) = index.pins.get(model) {
        return found(pinned, MatchType::Pinned);
    }
    if index.exact.contains_key(model) {
        return found(model, MatchType::Exact);
    }
    if !valid_model_name(model) {
        return PriceResolution::unmatched();
    }
    let candidates = model_price_candidates(model);
    if let Some(name) = candidates.iter().find(|c| index.exact.contains_key(*c)) {
        return found(name, MatchType::Normalized);
    }
    match candidates.last().and_then(|key| index.families.get(key)).map(Vec::as_slice) {
        None | Some([]) => PriceResolution::unmatched(),
        Some([name]) => found(name, MatchType::Normalized),
        Some(group) => PriceResolution { priced_model: None, match_type: MatchType::Ambiguous, candidates: group.to_vec() },
    }
}

fn round_nano(pico: i128) -> Option<i64> {
    let abs = pico.unsigned_abs();
    let nano = (abs + 500) / 1000;
    if nano > i64::MAX as u128 {
        return None;
    }
    let val = nano as i64;
    Some(if pico < 0 { -val } else { val })
}
pub fn price_usage(index: &PriceIndex, resolution: &PriceResolution, format: &str, usage: &TokenUsage) -> CapturedPrice {
    let mut result = CapturedPrice {
        cost_nano_usd: None,
        cost_reason: Some("no_usage".to_string()),
        priced_model: resolution.priced_model.clone(),
        price_match_type: resolution.match_type,
        price_tier_threshold_tokens: None,
        cache_read_savings_nano_usd: None,
    };
    let counts = [usage.input, usage.output, usage.cache, usage.cache_write];
    if counts.iter().all(Option::is_none) {
        return result;
    }
    result.cost_reason = Some("unpriced".into());
    let Some(price) = resolution.priced_model.as_ref().and_then(|name| index.exact.get(name)) else { return result };
    let [input, output, read, write] = counts.map(|n| i128::from(n.unwrap_or(0)));
    if [input, output, read, write].iter().any(|&n| n < 0) {
        return result;
    }
    let anthropic = format == "anthropic";
    let ordinary = if anthropic { input } else { (input - read - write).max(0) };
    let mut rates = &price.base;
    if price.tier.state != TierState::Base && (input + output + read + write) > 0 {
        let Some(threshold) = price.tier.threshold_tokens else { return result };
        let basis = if anthropic || usage.input.is_none() { input + read + write } else { input };
        let above = basis > threshold as i128;
        if usage.input.is_none() && !above {
            return result;
        }
        if above {
            if price.tier.state != TierState::Supported {
                return result;
            }
            result.price_tier_threshold_tokens = Some(threshold);
            rates = &price.tier.rates;
        }
    }
    if read > 0 {
        if let (Some(inp_r), Some(cr_r)) = (rates.input, rates.cache_read) {
            result.cache_read_savings_nano_usd = round_nano((inp_r as i128 - cr_r as i128) * read);
        }
    }
    let pairs = [(ordinary, rates.input), (output, rates.output), (read, rates.cache_read), (write, rates.cache_write)];
    let mut total: i128 = 0;
    for (count, rate) in pairs {
        if count == 0 {
            continue;
        }
        let Some(r) = rate else { return result };
        total = total.saturating_add((r as i128) * count);
    }
    if let Some(cost) = round_nano(total) {
        result.cost_nano_usd = Some(cost);
        result.cost_reason = None;
        if read == 0 {
            result.cache_read_savings_nano_usd = Some(0);
        }
    }
    result
}

/// Popular flagship model families included when `include_popular` is enabled so fresh gateways
/// have accurate cost capture immediately even before discovering models.
const POPULAR_MODELS: &str = "
    claude-opus-4-6 claude-sonnet-4-6 claude-haiku-4-5 claude-opus-4-5 claude-sonnet-4-5
    claude-opus-4 claude-sonnet-4 claude-3-7-sonnet-20250219 claude-3-5-sonnet-20241022 claude-3-5-haiku-20241022
    gpt-5 gpt-5-mini gpt-5-nano gpt-4.1 gpt-4.1-mini
    gpt-4.1-nano gpt-4o gpt-4o-mini o4-mini o3
    o3-mini o1 gemini-2.5-pro gemini-2.5-flash gemini-2.0-flash
    deepseek-chat deepseek-reasoner grok-3 grok-3-mini";
record! { CatalogPriceEntry { model: String, base: RateFields, tier: PriceTier, }}
/// Convert a decimal USD-per-token value (from number or string) into integer picoUSD/token.
pub fn quantize_usd_per_token(val: &Value) -> Option<i64> {
    let raw = val.as_f64().or_else(|| val.as_str()?.trim().parse().ok())?;
    let pico = (raw * 1_000_000_000_000.0).round();
    (raw >= 0.0 && pico <= MAX_RATE_PICO as f64).then_some(pico as i64)
}
static LITELLM_TIER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(input_cost_per_token|output_cost_per_token|cache_read_input_token_cost|cache_creation_input_token_cost)_above_(\d+)k_tokens$")
        .expect("valid litellm_tier_re")
});
fn project_litellm_entry(model: &str, obj: &serde_json::Map<String, Value>) -> CatalogPriceEntry {
    let base = RateFields {
        input: obj.get("input_cost_per_token").and_then(quantize_usd_per_token),
        output: obj.get("output_cost_per_token").and_then(quantize_usd_per_token),
        cache_read: obj.get("cache_read_input_token_cost").and_then(quantize_usd_per_token),
        cache_write: obj.get("cache_creation_input_token_cost").and_then(quantize_usd_per_token),
    };
    let mut by_threshold: BTreeMap<i64, RateFields> = BTreeMap::new();
    for (k, v) in obj {
        if let Some(caps) = LITELLM_TIER_RE.captures(k) {
            let field_name = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let thresh_k: i64 = caps.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            if thresh_k <= 0 {
                continue;
            }
            let threshold = thresh_k.saturating_mul(1000);
            let amount = quantize_usd_per_token(v);
            let rates = by_threshold.entry(threshold).or_default();
            match field_name {
                "input_cost_per_token" => rates.input = amount,
                "output_cost_per_token" => rates.output = amount,
                "cache_read_input_token_cost" => rates.cache_read = amount,
                "cache_creation_input_token_cost" => rates.cache_write = amount,
                _ => {}
            }
        }
    }
    let tier = match by_threshold.first_key_value() {
        None => PriceTier::default(),
        Some((&threshold, rates)) if by_threshold.len() == 1 && rates.input.is_some() && rates.output.is_some() => {
            PriceTier { state: TierState::Supported, threshold_tokens: Some(threshold), rates: rates.clone() }
        }
        Some((&threshold, _)) => PriceTier { state: TierState::Unsupported, threshold_tokens: Some(threshold), ..PriceTier::default() },
    };
    CatalogPriceEntry { model: model.to_string(), base, tier }
}

/// Both catalogs prioritize exact matches, then normalized names, then a bounded number of family members.
/// Observed models have priority over the optional popular set. Return results in model name order.
fn select_catalog(
    observed: &[String], include_popular: bool, limit: usize, families: HashMap<String, Vec<String>>, family_limit: usize, lookup: impl Fn(&str) -> Option<CatalogPriceEntry>,
) -> Vec<CatalogPriceEntry> {
    let mut seen = HashSet::new();
    let popular = POPULAR_MODELS.split_whitespace().filter(|_| include_popular);
    let targets = observed.iter().map(String::as_str).chain(popular).filter(|&m| valid_model_name(m) && seen.insert(m));
    let mut picked = BTreeMap::new();
    for model in targets {
        if picked.len() >= limit {
            break;
        }
        let candidates = model_price_candidates(model);
        let direct = candidates.iter().find_map(|name| lookup(name));
        if let Some(entry) = direct {
            picked.insert(entry.model.clone(), entry);
        } else if let Some(group) = candidates.last().and_then(|name| families.get(name)) {
            for entry in group.iter().take(family_limit).filter_map(|name| lookup(name)) {
                picked.insert(entry.model.clone(), entry);
                if picked.len() == limit {
                    break;
                }
            }
        }
    }
    picked.into_values().collect()
}

/// Select relevant entries from LiteLLM's `model_prices_and_context_window.json`.
pub fn parse_litellm_catalog(catalog: &Value, observed_models: &[String], include_popular: bool, max_entries: usize) -> (Vec<CatalogPriceEntry>, usize) {
    let Some(map) = catalog.as_object() else { return (Vec::new(), 0) };
    let valid = |name: &str| name != "sample_spec" && valid_model_name(name);
    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for model in map.keys().filter(|m| valid(m)) {
        if let Some(family) = model_price_candidates(model).pop() {
            families.entry(family).or_default().push(model.clone());
        }
    }
    // Prefer unprefixed names before cloud aliases.
    for group in families.values_mut() {
        group.sort_by(|a, b| (a.contains('/'), a.len(), a).cmp(&(b.contains('/'), b.len(), b)));
    }
    let entries = select_catalog(observed_models, include_popular, max_entries, families, 4, |name| {
        let obj = map.get(name).filter(|_| valid(name))?.as_object()?;
        let entry = project_litellm_entry(name, obj);
        entry.base.has_any().then_some(entry)
    });
    (entries, map.len())
}

/// Select relevant entries from OpenRouter's `GET https://openrouter.ai/api/v1/models` response.
pub fn parse_openrouter_catalog(catalog: &Value, observed_models: &[String], include_popular: bool, max_entries: usize) -> (Vec<CatalogPriceEntry>, usize) {
    let Some(items) = catalog.get("data").and_then(|v| v.as_array()) else { return (Vec::new(), 0) };
    let total_catalog = items.len();
    let mut by_id: HashMap<String, CatalogPriceEntry> = HashMap::new();
    let mut families: HashMap<String, Vec<String>> = HashMap::new();
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else { continue };
        if !valid_model_name(id) {
            continue;
        }
        let Some(pricing) = item.get("pricing").and_then(|v| v.as_object()) else { continue };
        let base = RateFields {
            input: pricing.get("prompt").and_then(quantize_usd_per_token),
            output: pricing.get("completion").and_then(quantize_usd_per_token),
            cache_read: pricing.get("input_cache_read").and_then(quantize_usd_per_token),
            cache_write: pricing.get("input_cache_write").and_then(quantize_usd_per_token),
        };
        if !base.has_any() {
            continue;
        }
        let clean_name = id.split_once('/').map(|(_, r)| r).unwrap_or(id).to_string();
        let store_name = if valid_model_name(&clean_name) && !by_id.contains_key(&clean_name) { clean_name } else { id.to_string() };
        if let Some(fam) = model_price_candidates(&store_name).pop() {
            families.entry(fam).or_default().push(store_name.clone());
        }
        by_id.insert(store_name.clone(), CatalogPriceEntry { model: store_name, base, tier: PriceTier::default() });
    }
    let entries = select_catalog(observed_models, include_popular, max_entries, families, 2, |name| by_id.get(name).cloned());
    (entries, total_catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn price_resolution_and_exact_cost_capture() {
        let record = PriceRecord {
            model: "claude-sonnet-4".to_string(),
            catalog_imported: true,
            catalog_base: RateFields {
                input: Some(3_000_000),    // $3 / 1M tokens -> 3_000_000 picoUSD / token
                output: Some(15_000_000),  // $15 / 1M tokens
                cache_read: Some(300_000), // $0.30 / 1M tokens
                cache_write: Some(3_750_000),
            },
            override_base: RateFields::default(),
            catalog_tier: PriceTier::default(),
            override_tier: RateFields::default(),
        };
        let idx = build_price_index(&[record], &[]);
        let res = resolve_price(&idx, Some("anthropic/claude-sonnet-4-20250514"));
        assert_eq!(res.match_type, MatchType::Normalized);
        assert_eq!(res.priced_model.as_deref(), Some("claude-sonnet-4"));
        let captured = price_usage(&idx, &res, "anthropic", &TokenUsage { input: Some(1000), output: Some(500), cache: Some(2000), cache_write: None });
        // input: 1000 * 3_000_000 = 3_000_000_000 pico = 3_000_000 nano ($0.003) output: 500 * 15_000_000 = 7_500_000_000 pico = 7_500_000 nano ($0.0075)
        // cache_read: 2000 * 300_000 = 600_000_000 pico = 600_000 nano ($0.0006) total = 11_100_000 nano ($0.0111)
        assert_eq!(captured.cost_nano_usd, Some(11_100_000));
        assert_eq!(captured.cost_reason, None);
        // savings = (3_000_000 - 300_000) * 2000 / 1000 = 5_400_000 nano
        assert_eq!(captured.cache_read_savings_nano_usd, Some(5_400_000));
    }
    #[test]
    fn litellm_and_openrouter_catalog_parsers_extract_rates_and_tiers() {
        let litellm = serde_json::json!({"sample_spec": { "input_cost_per_token": 0.01 }, "claude-sonnet-4": {
                "input_cost_per_token": 0.000003, "output_cost_per_token": 0.000015, "cache_read_input_token_cost": 0.0000003,
                "cache_creation_input_token_cost": 0.00000375, "input_cost_per_token_above_200k_tokens": 0.000006,
                "output_cost_per_token_above_200k_tokens": 0.0000225}});
        let (entries, total) = parse_litellm_catalog(&litellm, &["anthropic/claude-sonnet-4-20250514".to_string()], false, 100);
        assert_eq!(total, 2);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].model, "claude-sonnet-4");
        assert_eq!(entries[0].base.input, Some(3_000_000));
        assert_eq!(entries[0].base.output, Some(15_000_000));
        assert_eq!(entries[0].base.cache_read, Some(300_000));
        assert_eq!(entries[0].base.cache_write, Some(3_750_000));
        assert_eq!(entries[0].tier.state, TierState::Supported);
        assert_eq!(entries[0].tier.threshold_tokens, Some(200_000));
        assert_eq!(entries[0].tier.rates.input, Some(6_000_000));
        let openrouter = serde_json::json!({"data": [{"id": "openai/gpt-4o", "pricing": {"prompt": "0.0000025",
                    "completion": "0.00001", "input_cache_read": "0.00000125"}}]});
        let (or_entries, or_total) = parse_openrouter_catalog(&openrouter, &["gpt-4o".to_string()], false, 100);
        assert_eq!(or_total, 1);
        assert_eq!(or_entries.len(), 1);
        assert_eq!(or_entries[0].model, "gpt-4o");
        assert_eq!(or_entries[0].base.input, Some(2_500_000));
        assert_eq!(or_entries[0].base.output, Some(10_000_000));
        assert_eq!(or_entries[0].base.cache_read, Some(1_250_000));
    }
}
