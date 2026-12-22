use crate::db::models::{GatewayKey, GatewayModelTarget, Provider, Route, WireFormat};
use crate::db::ConfigSnapshot;
use crate::domain::model_map::{glob_match, supports_model};
/// Route resolution precedence:
/// 1. Explicit gateway key route binding (`gateway_key.route_id`)
/// 2. First non-default route (ordered by `position, id`) whose `model_patterns` match `model`
/// 3. Default route (`is_default == true`)
pub fn resolve_route<'a>(config: &'a ConfigSnapshot, gateway_key: &GatewayKey, model: Option<&str>) -> Option<&'a Route> {
    let routes = &config.routes;
    gateway_key
        .route_id
        .and_then(|id| routes.iter().find(|r| r.id == id))
        .or_else(|| {
            let m = model?;
            routes.iter().find(|r| !r.is_default && r.model_patterns.iter().any(|p| glob_match(p, m)))
        })
        .or_else(|| routes.iter().find(|r| r.is_default))
}

/// Filter a route's ordered provider chain to enabled providers that support the requested format (or explicit translation) and model allowlist.
pub fn candidate_providers<'a>(config: &'a ConfigSnapshot, route: &Route, format: WireFormat, model: Option<&str>) -> Vec<&'a Provider> {
    route.provider_ids.iter().filter_map(|pid| config.providers.get(pid)).filter(|p| p.enabled && target_format(p, format).is_some() && supports_model(p, model)).collect()
}
pub fn resolve_gateway_model<'a>(gateway_key: &'a GatewayKey, model: &str) -> Option<&'a GatewayModelTarget> {
    super::model_map::mapped(&gateway_key.model_map, model, |_| true)
}
pub fn mapped_provider<'a>(config: &'a ConfigSnapshot, target: &GatewayModelTarget, format: WireFormat) -> Option<&'a Provider> {
    config.providers.get(&target.provider_id).filter(|provider| provider.enabled && target_format(provider, format).is_some())
}
/// Prefer passthrough. Translation is opt-in and only available between the two chat formats.
pub(crate) fn target_format(provider: &Provider, format: WireFormat) -> Option<WireFormat> {
    if provider.formats.contains(&format) {
        return Some(format);
    }
    if provider.protocol_mode != crate::db::models::ProtocolMode::Translate {
        return None;
    }
    let target = match format {
        WireFormat::OpenAiChat => WireFormat::Anthropic,
        WireFormat::Anthropic => WireFormat::OpenAiChat,
        _ => return None,
    };
    provider.formats.contains(&target).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_precedence_key_binding_then_pattern_then_default() {
        let route = |id, name: &str, patterns: &[&str], is_default, position, provider| Route {
            id,
            name: name.into(),
            is_default,
            position,
            model_patterns: patterns.iter().map(|s| s.to_string()).collect(),
            provider_ids: vec![provider],
        };
        let cfg = ConfigSnapshot {
            version: 1,
            routes: vec![route(2, "claude", &["claude-*"], false, 10, 1), route(3, "pinned-vip", &[], false, 20, 2), route(1, "default", &[], true, 1000, 3)],
            ..Default::default()
        };
        for (route_id, model, expected) in [(Some(3), "claude-3-5-sonnet", 3), (None, "claude-3-5-sonnet", 2), (None, "gpt-4o", 1)] {
            let key = GatewayKey { id: 1, name: "vip".into(), key_hash: "h".into(), key_prefix: "sk-gw-1".into(), route_id, enabled: true, ..Default::default() };
            assert_eq!(resolve_route(&cfg, &key, Some(model)).unwrap().id, expected);
        }
    }
    #[test]
    fn gateway_model_mapping_prefers_exact_name_then_matches_globs() {
        let target = |provider_id, model: &str| GatewayModelTarget { provider_id, model: model.into() };
        let key = GatewayKey {
            id: 1,
            name: "mapped".into(),
            key_hash: "h".into(),
            key_prefix: "sk-gw-1".into(),
            model_map: std::collections::BTreeMap::from([("gpt-6-*".into(), target(1, "gpt-6.1-sol")), ("gpt-6.3-astra".into(), target(2, "gpt-6.3-astra"))]),
            enabled: true,
            ..Default::default()
        };
        assert_eq!(resolve_gateway_model(&key, "gpt-6-luna").unwrap().model, "gpt-6.1-sol");
        assert_eq!(resolve_gateway_model(&key, "gpt-6.3-astra").unwrap().provider_id, 2);
        assert!(resolve_gateway_model(&key, "gpt-5").is_none());
    }
}
