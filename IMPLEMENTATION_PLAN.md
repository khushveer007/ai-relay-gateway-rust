# AI Relay Gateway (Rust) — Implementation Plan

## Milestone 1: Analysis & Architecture Documentation
- [x] Inspect entire reference repository (`src/worker`, `src/shared`, `src/dashboard`, `migrations`, `test`, `.planning`).
- [x] Produce [ARCHITECTURE.md](file:///home/opsa/Projects/rust-gateway/ARCHITECTURE.md), [IMPLEMENTATION_PLAN.md](file:///home/opsa/Projects/rust-gateway/IMPLEMENTATION_PLAN.md), and [AGENTS.md](file:///home/opsa/Projects/rust-gateway/AGENTS.md).

## Milestone 2: Core Crate, Configuration, Security, and SQLite Persistence
- Initialize Cargo project (`ai-relay-gateway`) with modular library (`src/lib.rs`) and CLI binary (`src/main.rs`).
- Implement `config`: environment loading, secure defaults (`127.0.0.1:8080`, explicit `ALLOW_PUBLIC_BIND` guard, secret validation).
- Implement `crypto`: AES-256-GCM credential encryption (`v1:` versioned + legacy base64 decryption compatibility), SHA-256 token hashing, CSPRNG `sk-gw-...` generation, Argon2id admin password hashing/verification, key hint masking, sensitive header/secret redaction.
- Implement `security`: SSRF URL validation & custom DNS-resolving IP guard (`SafeDnsResolver`), sliding-window / token-bucket rate limiters (login brute-force, admin mutation, gateway key RPM).
- Implement `db`: SQLx SQLite WAL pool setup, embedded SQL migrations (`migrations/0001_init.sql`), strongly-typed repository queries, config snapshot loader, `audit_logs`, `admin_sessions`, and online backup/restore helpers.

## Milestone 3: Domain Engine (Providers, Keys, Routing, Classifier, Pricing)
- Implement `domain::pricing`: exact integer pico/nano-USD pricing index, normalization, alias resolution, tiered pricing, cache read savings, and daily cost rollup.
- Implement `domain::model_map`: exact & glob wildcard matching (`*`, `?`), allowlist filtering.
- Implement `domain::error_rules`: linear-time Rust `regex` classifier, status code spec parser (`402`, `401,403`, `500-599`), `Retry-After` parser, drop-list rule builder, embedded JSON/SSE error extraction.
- Implement `domain::routing`: 3-level route precedence (gateway key binding -> model pattern -> default), ordered provider chains.
- Implement `domain::runtime`: lock-free `ArcSwap<ConfigSnapshot>`, `DashMap<i64, Arc<KeyRuntime>>` with RAII `KeyPermit` concurrency guards, `sequential`/`round_robin`/`weighted` key selection, `ProviderCircuit` (Closed/Open/Half-Open), and `RetryBudget` storm protection.

## Milestone 4: Proxy Engine, Advanced SSE Streaming, and Background Services
- Implement `proxy::formats`: path format detection, structural top-level JSON `model` extraction & surgical UTF-8 byte-span replacement (preserving all unknown fields), upstream/client header sanitization, format-native error responses, opt-in protocol translation.
- Implement `proxy::sse`: incremental UTF-8 SSE event boundary parser, `peek_sse_stream` (timeout + byte cap + error event detection before committing client headers), backpressured streaming body with idle timeout, immediate upstream cancellation on client disconnect, and streaming `UsageTap`.
- Implement `proxy::forward`: full failover loop with retry budgets, circuit breakers, exponential backoff with jitter, request deadlines, gateway vs upstream latency tracking, `/v1/models` aggregation, and `/v1/messages/count_tokens`.
- Implement `upstream::client`: shared `reqwest` + `rustls` pool with SSRF-safe DNS resolver, balance checking (`standard`/`custom`), 1-token key tester, and `/v1/models` discovery.
- Implement `background`: supervised `CancellationToken`-managed workers for batched log writing, cooldown recovery, exhausted key recovery, balance refresh, model cache refresh, provider health probes, cost rollup & log retention cleanup, and SQLite maintenance.

## Milestone 5: Admin API, Real-Time SSE, Backup/Restore, and CLI Utilities
- Implement `admin`: modular Axum routers (`auth`, `providers`, `keys`, `routes`, `rules`, `gateway_keys`, `prices`, `stats`, `logs`, `health`, `settings`, `backup`, `events`), session + CSRF middleware, audit logging on every mutation, and real-time SSE `/api/admin/events`.
- Implement CLI subcommands: `serve`, `hash-password`, `rotate-encryption-key`, `backup`, `restore`, `import-legacy`, `migrate`.

## Milestone 6: Admin Dashboard (React + TypeScript + Tailwind + shadcn/ui)
- Initialize `web/` with Vite, React 19, TypeScript, Tailwind CSS v4, Lucide icons, Recharts, and polished shadcn/ui primitives.
- Implement Light & Dark themes, persistent session + CSRF handling, live SSE updates, and all 12 views:
  1. Overview & System Status
  2. Providers
  3. API Keys
  4. Gateway Keys (+ client setup snippets)
  5. Routes
  6. Models & Pricing
  7. Error Rules (+ interactive rule tester)
  8. Live Request Logs
  9. Usage Analytics
  10. Provider Health
  11. System Settings (+ Audit Logs)
  12. Backup & Restoration
- Build production bundle into `web/dist/` and embed into the Rust binary via `rust-embed`.

## Milestone 7: Benchmarks, Deployment, CI/CD, and Installation Tooling
- Add Criterion / async benchmarks (`benches/gateway_bench.rs`) measuring routing overhead, key selection concurrency, error classification, SSE parsing/streaming TTFB, and concurrent throughput.
- Add multi-arch `Dockerfile`, `docker-compose.yml`, `deploy/ai-relay-gateway.service` (systemd), `deploy/Caddyfile`, `.env.example`, `scripts/install.sh`, `scripts/upgrade.sh`, `scripts/backup.sh`, `scripts/restore.sh`.
- Add `.github/workflows/ci.yml` and `.github/workflows/release.yml` (automated fmt, clippy, tests, frontend checks, and AMD64/ARM64 Linux release artifacts).

## Milestone 8: Comprehensive Verification
- Unit and integration tests with deterministic local mock upstream HTTP/SSE servers covering all 14 required test categories.
- Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo bench --no-run`, frontend `tsc` + `vite build`, and live end-to-end smoke verification against a running binary.
