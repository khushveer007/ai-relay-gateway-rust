---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# Testing Patterns

**Analysis Date:** 2026-12-10

## Test Framework

**Runner**

- Use Cargo's built-in Rust harness with `#[test]` for synchronous tests and Tokio 1 `#[tokio::test]` for async tests. The project uses Rust 2021 and declares Rust 1.89 as its minimum version. CI uses stable Rust. See `Cargo.toml`, `src/proxy/sse.rs`, `tests/integration.rs`, and `.github/workflows/ci.yml`.
- Use Criterion 0.5 with `async_tokio` for benchmarks. Cargo declares `gateway_bench` with `harness = false`. See `Cargo.toml` and `benches/gateway_bench.rs`.
- The frontend verification scripts are TypeScript `tsc --noEmit` and Vite `vite build`. No frontend test runner or assertion library is configured. See `web/package.json`, `web/tsconfig.json`, and `.github/workflows/ci.yml`.

**Assertion library**

- Use standard Rust `assert!`, `assert_eq!`, and pattern matching. Unwrap fixture setup and expected successful operations to fail at the call site. Compare Axum status codes and decoded `serde_json::Value` fields in router tests. See `src/proxy/sse.rs` and `tests/integration.rs`.

**Run commands**

Run these commands from the repository root. Build the dashboard before Rust checks so `rust-embed` sees the bundle and the dashboard smoke assertion can find the built HTML and asset references. CI installs frontend dependencies with Node 22 and a lockfile-backed `npm ci`. See `web/package-lock.json`, `src/static_assets.rs`, `tests/integration.rs`, `AGENTS.md`, and `.github/workflows/ci.yml`.

```bash
(cd web && npm ci --no-audit --no-fund && npm run typecheck && npm run build)
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo bench --no-run
```

Use `cargo test --lib` for library unit tests and select an integration scenario by name when iterating. Run the Criterion harness directly for performance measurements. See `Cargo.toml`, `tests/integration.rs`, `benches/gateway_bench.rs`, and `README.md`.

```bash
cargo test --lib
cargo test --test integration test_image_generation_and_multipart_edit_forwarding
cargo bench --bench gateway_bench
```

**CI and release checks**

- On pull requests and pushes to `main`, the CI `frontend` job installs from `web/package-lock.json`, typechecks and builds under `web/`, then uploads `web/dist` as `web-dist`. The dependent `rust` job downloads that artifact and runs formatting, Clippy with warnings denied, all Cargo test targets, and a benchmark compile. See `.github/workflows/ci.yml`.
- A separate CI job runs `rustsec/audit-check`. The repository's audit exceptions are recorded in `.cargo/audit.toml`. See `.github/workflows/ci.yml` and `.cargo/audit.toml`.
- The release workflow typechecks and builds the dashboard, passes its artifact to the Linux binary build matrix, and builds the release binary for x86_64 and AArch64. The container build runs frontend checks in its web stage and copies the resulting bundle into the Rust build stage. See `.github/workflows/release.yml` and `Dockerfile`.

## Test File Organization

**Location**

- Put small Rust unit tests in a `#[cfg(test)] mod tests` beside the implementation. Put tests spanning Axum routing, persistence, workers, or upstream HTTP in `tests/integration.rs`. Keep performance cases in `benches/gateway_bench.rs`.

**Naming**

- Name unit functions after the behavior, such as `glob_matches_wildcards_case_insensitively`. The integration suite uses `test_` plus the scenario, such as `test_image_format_migration_and_default_provider_formats`. Benchmark labels identify the subsystem and measured operation with a slash, such as `payload/extract_and_rewrite_model_128kb`. See `src/domain/model_map.rs`, `tests/integration.rs`, and `benches/gateway_bench.rs`.

**Structure**

```text
src/
  domain/          # Co-located policy tests, e.g. model_map.rs and pricing.rs
  proxy/           # Co-located parser and stream tests in formats.rs and sse.rs
  crypto.rs        # Co-located crypto helper tests
  security/mod.rs  # Co-located security helper tests
tests/
  integration.rs   # Shared harness and gateway request scenarios
benches/
  gateway_bench.rs # Criterion groups and benchmark fixture
web/
  package.json     # Typecheck and build scripts
```

## Test Structure

**Suite organization**

Unit tests use `use super::*` to access the implementation under test. This example is from `src/domain/model_map.rs`.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards_case_insensitively() {
        assert!(glob_match("claude-*", "claude-3-7-sonnet-20250219"));
        assert!(glob_match("CLAUDE-3-?-SONNET*", "claude-3-5-sonnet-latest"));
        assert!(glob_match("*", "anything"));
        assert!(!glob_match("gpt-4*", "claude-3-opus"));
        assert!(!glob_match("gpt-?", "gpt-4o"));
    }
}
```

**Setup, teardown, and assertions**

- Give each async scenario its own `TestHarness`. The harness keeps a `TempDir` alive, creates a file-backed SQLite database with `init_pool`, builds real `AppState` and the gateway router, and starts the log writer. `AppConfig::for_test` leaves periodic maintenance workers disabled. See `tests/integration.rs`, `src/db/mod.rs`, `src/config.rs`, and `src/background/mod.rs`.
- Drive the gateway in process using `tower::ServiceExt::oneshot` on a cloned router. Construct a request with `Request::builder()`, assert status and pertinent headers, then decode a bounded response body and assert fields or text. See `tests/integration.rs`.
- Keep the temporary directory and mock tasks scoped to a single Tokio test. The harness retains the directory, and the mock server tasks run on that test's runtime. For streaming cancellation, explicitly drop the response body and assert resource release. See `tests/integration.rs`.

## Mocking

**Framework and pattern**

Use real Axum routes with scripted responses to stand in for upstream HTTP servers. The shared helper binds an ephemeral loopback port so scenarios can run concurrently. See `tests/integration.rs`.

```rust
async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}
```

**What to mock**

- Model external provider responses with route closures returning controlled statuses, JSON, multipart echoes, or fragmented event streams. Use shared atomic counters when the observable result includes attempt count or cancellation. Enable private upstreams only in the test configuration for scenarios that target loopback mocks. See `tests/integration.rs`, `src/config.rs`, and `AGENTS.md`.
- Feed pure stream tests with `futures_util::stream::iter` and fixed `Bytes` chunks. Exercise price catalog parsing with inline JSON rather than fetching catalogs. See `src/proxy/sse.rs` and `src/domain/pricing.rs`.

**What to exercise directly**

- Keep the real gateway router, SQLx pool, migrations, configuration loading, and forwarded request path in integration scenarios. Assert policy helpers directly in unit tests. See `tests/integration.rs`, `src/db/mod.rs`, and `src/domain/routing.rs`.

## Fixtures and Factories

**Test data**

- Build local fixtures using typed literals and `Default` for fields the case does not exercise. `mock_config()` supplies ordered routing fixtures and `sample_snapshot()` supplies Criterion data. See `src/domain/routing.rs` and `benches/gateway_bench.rs`.
- Populate integration scenarios with `TestHarness` provider, route, and binding helpers. These use SQLx inserts and reload runtime configuration after fixture writes. Keep JSON and multipart fixture data near the assertions it supports. See `tests/integration.rs` and `src/proxy/formats.rs`.
- Freeze time where the production function accepts a reference timestamp. The rollup test writes a historical row and verifies deletion count and the aggregate amount with a fixed UTC reference time. See `tests/integration.rs`.

**Location**

- Fixtures live inline or in helper functions in the unit-test modules, integration harness, and benchmark file. No separate fixtures tree is used. See `src/domain/pricing.rs`, `src/domain/routing.rs`, `tests/integration.rs`, and `benches/gateway_bench.rs`.

## Coverage

**Requirements**

- No coverage threshold, reporting command, or upload is configured. The automated gates are typecheck, build, formatting, Clippy, Cargo tests, benchmark compilation, and dependency audit. See `Cargo.toml`, `web/package.json`, and `.github/workflows/ci.yml`.

**View coverage**

- Not configured in `Cargo.toml`, `web/package.json`, or `.github/workflows/ci.yml`.

## Test Types

**Unit tests**

- Cover route ordering and wildcard matching, pricing resolution and exact cost arithmetic, error classification, circuit and retry-budget behavior, structural request rewriting, and stream decoding and usage extraction. Add focused edge cases in the module that owns the behavior. See `src/domain/routing.rs`, `src/domain/model_map.rs`, `src/domain/pricing.rs`, `src/domain/error_rules.rs`, `src/domain/runtime.rs`, `src/proxy/formats.rs`, and `src/proxy/sse.rs`.

**Integration tests**

- Cover route precedence and unknown-field preservation, JSON image generation and multipart edits, retry and timeout behavior, streaming and disconnect cancellation, admin controls and persistence, rollup and legacy import, and upgrade compatibility for image formats. The migration scenario seeds compatible and incompatible providers, applies the migration SQL, reloads the snapshot, and checks provider formats and create defaults. See `tests/integration.rs` and `migrations/0002_enable_image_formats.sql`.
- The bundled dashboard smoke assertion requests `/` in process and checks for `200 OK`, the React root element, and asset references. Browser interaction, accessibility behavior, and page flows have no automated browser suite. See `tests/integration.rs`, `src/static_assets.rs`, `web/package.json`, and `.github/workflows/ci.yml`.

**Benchmarks**

- Build inputs outside the measured loop and pass inputs or outputs through Criterion's `black_box`. The suite measures route resolution, key selection, classification, 128 KiB payload rewriting, and SSE peeking and usage extraction. Use `to_async` with a Tokio runtime for the async case. See `benches/gateway_bench.rs` and `Cargo.toml`.

## Common Patterns

**Async testing**

Use `#[tokio::test]` for stream and router work. An excerpt of the dashboard smoke assertion in `tests/integration.rs` shows the in-process request pattern using the initialized `TestHarness`.

```rust
let spa = h
    .app
    .clone()
    .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
    .await
    .unwrap();
assert_eq!(spa.status(), StatusCode::OK);
```

**Error testing**

Assert the expected failure at the relevant boundary. This fixture assertion checks SQLite's rollup ordering constraint in `tests/integration.rs`.

```rust
let blocked = sqlx::query("DELETE FROM request_logs")
    .execute(&h.state.db)
    .await;
assert!(blocked.is_err());
```

- For forwarding regressions, assert the observed status and attempt count. For stream-peek failures, match the typed outcome. For timing-sensitive paths, use fixed chunks and deliberately short or delayed fixtures as appropriate to the scenario. See `tests/integration.rs` and `src/proxy/sse.rs`.

---

*Testing analysis: 2026-12-10*
