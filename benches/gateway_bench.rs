use ai_relay_gateway::db::models::{BalanceMode, ErrorAction, ErrorRule, GatewayKey, KeyStrategy, Provider, ProviderKey, Route, WireFormat};
use ai_relay_gateway::db::ConfigSnapshot;
use ai_relay_gateway::domain::error_rules::classify;
use ai_relay_gateway::domain::routing::resolve_route;
use ai_relay_gateway::domain::runtime::RuntimeState;
use ai_relay_gateway::proxy::formats::{extract_top_level_model, replace_model_bytes};
use ai_relay_gateway::proxy::sse::{peek_sse_stream, UsageTap};
use bytes::Bytes;
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use futures_util::stream;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
fn sample_snapshot() -> ConfigSnapshot {
    let mut providers = HashMap::new();
    let mut keys_by_provider = HashMap::new();
    for pid in 1..=5 {
        providers.insert(
            pid,
            Provider {
                id: pid,
                name: format!("provider-{pid}"),
                provider_type: "relay".into(),
                base_url: format!("https://relay-{pid}.example.com"),
                formats: WireFormat::ALL.to_vec(),
                key_strategy: KeyStrategy::RoundRobin,
                model_map: BTreeMap::from([("claude-3-7-sonnet-*".into(), "claude-3-7-sonnet-20250219".into())]),
                models: vec!["claude-3-7-sonnet-20250219".into(), "gpt-4o".into()],
                balance_mode: BalanceMode::None,
                balance_divisor: 1.0,
                recheck_hours: 6.0,
                parse_usage: true,
                supports_streaming: true,
                timeout_ms: 60_000,
                stream_idle_timeout_ms: 90_000,
                cb_failure_threshold: 5,
                cb_cooldown_s: 60,
                enabled: true,
                health_status: "healthy".into(),
                ..Default::default()
            },
        );
        let mut keys = Vec::new();
        for k in 0..10 {
            let kid = pid * 100 + k;
            keys.push(ProviderKey {
                id: kid,
                provider_id: pid,
                alias: format!("key-{k}"),
                key_enc: "enc".into(),
                key_version: 1,
                key_hint: "sk-ab…1234".into(),
                priority: k,
                weight: (k % 3) + 1,
                balance: Some(100.0),
                ..Default::default()
            });
        }
        keys_by_provider.insert(pid, keys);
    }
    let routes = vec![
        Route { id: 2, name: "claude".into(), model_patterns: vec!["claude-*".into()], is_default: false, position: 10, provider_ids: vec![1, 2, 3] },
        Route {
            id: 3,
            name: "openai".into(),
            model_patterns: vec!["gpt-*".into(), "o1-*".into(), "o3-*".into()],
            position: 20,
            provider_ids: vec![4, 5],
            ..Default::default()
        },
        Route { id: 1, name: "default".into(), model_patterns: vec![], is_default: true, position: 1000, provider_ids: vec![1, 2, 3, 4, 5] },
    ];
    let rules = vec![
        ErrorRule {
            id: 1,
            priority: 10,
            body_regex: Some("insufficient[_ ]?(quota|balance)|余额不足|credit balance is too low".into()),
            action: ErrorAction::Exhausted,
            enabled: true,
            ..Default::default()
        },
        ErrorRule { id: 2, priority: 60, status_codes: "429".into(), action: ErrorAction::RateLimited, cooldown_s: Some(60), enabled: true, ..Default::default() },
        ErrorRule { id: 3, priority: 70, status_codes: "408,500-599".into(), action: ErrorAction::UpstreamError, enabled: true, ..Default::default() },
    ];
    ConfigSnapshot { version: 1, providers, keys_by_provider, routes, rules, ..Default::default() }
}

fn bench_routing_and_selection(c: &mut Criterion) {
    let snap = sample_snapshot();
    let gk = GatewayKey { id: 1, name: "dev".into(), key_hash: "h".into(), key_prefix: "sk-gw-1".into(), enabled: true, ..Default::default() };
    c.bench_function("routing/resolve_route", |b| {
        b.iter(|| {
            let r = resolve_route(black_box(&snap), black_box(&gk), black_box(Some("claude-3-7-sonnet-20250219")));
            black_box(r);
        })
    });
    let rt = RuntimeState::new(snap.clone());
    let provider = snap.providers.get(&1).unwrap();
    let keys = snap.keys_by_provider.get(&1).unwrap();
    c.bench_function("keys/select_round_robin_10", |b| {
        b.iter(|| {
            let selected = rt.select_keys(black_box(provider), black_box(keys), black_box(1_700_000_000_000));
            black_box(selected);
        })
    });
    c.bench_function("classifier/classify_429_and_body", |b| {
        let body = r#"{"error":{"message":"Rate limit reached for requests per min"}}"#;
        b.iter(|| {
            let cls = classify(black_box(&snap.rules), 1, 429, black_box(body), Some("30"));
            black_box(cls);
        })
    });
}

fn bench_payload_and_sse(c: &mut Criterion) {
    // Realistic 128 KiB request payload
    let padding = "x".repeat(128 * 1024);
    let large_body = Bytes::from(format!(r#"{{"messages":[{{"role":"user","content":"{padding}"}}],"model":"claude-3-7-sonnet-20250219","stream":true}}"#));
    c.bench_function("payload/extract_and_rewrite_model_128kb", |b| {
        b.iter(|| {
            let (m, span) = extract_top_level_model(black_box(&large_body));
            let replaced = replace_model_bytes(black_box(&large_body), span, "claude-mapped");
            black_box((m, replaced));
        })
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let sse_chunks: Vec<Bytes> = vec![
        Bytes::from_static(b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":500}}}\n\n"),
        Bytes::from_static(b"event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hello world\"}}\n\n"),
        Bytes::from_static(b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":25}}\n\n"),
    ];
    c.bench_function("sse/peek_and_usage_tap", |b| {
        b.to_async(&runtime).iter(|| async {
            let iter = sse_chunks.clone().into_iter().map(Ok::<Bytes, std::io::Error>);
            let outcome = peek_sse_stream(stream::iter(iter), Duration::from_secs(1)).await.unwrap();
            let mut tap = UsageTap::new(WireFormat::Anthropic);
            if let ai_relay_gateway::proxy::sse::PeekOutcome::Content { head, .. } = outcome {
                tap.feed_sse_bytes(&head);
            }
            for ch in &sse_chunks[1..] {
                tap.feed_sse_bytes(ch);
            }
            tap.finish_sse();
            black_box(tap.usage);
        })
    });
}
criterion_group!(benches, bench_routing_and_selection, bench_payload_and_sse);
criterion_main!(benches);
