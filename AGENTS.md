# AGENTS.md — AI Relay Gateway (Rust)

## Project Overview

Self-hosted, single-binary Rust AI Relay Gateway built with Axum, Tokio, Reqwest (Rustls), SQLx (SQLite WAL), and an embedded React + TypeScript + Tailwind CSS admin dashboard.

## Repository Layout

- `src/main.rs` — CLI entry point (`serve`, `hash-password`, `rotate-encryption-key`, `backup`, `restore`, `import-legacy`, `migrate`).
- `src/lib.rs` — Library root exporting `AppState`, router builder, and domain modules for integration testing.
- `src/config.rs` — Environment & runtime configuration with secure default guards.
- `src/crypto.rs` — AES-256-GCM encryption, Argon2id password hashing, SHA-256 hashing, CSPRNG token generation, redaction helpers.
- `src/security/` — SSRF URL/IP validation, custom `SafeDnsResolver`, rate limiters.
- `src/db/` — SQLx SQLite WAL pool, migrations, repositories, backup/restore, legacy importer.
- `src/domain/` — Pricing engine, glob model mapping, ReDoS-safe error classifier, route resolver, runtime state (`ArcSwap`, `KeyPermit`, `ProviderCircuit`, `RetryBudget`).
- `src/proxy/` — Request format detection, structural model extraction/rewrite, SSE peek & streaming engine, token usage tap, failover forwarder.
- `src/upstream/` — Shared Rustls HTTP client, balance checker, key tester, model discovery.
- `src/admin/` — Modular Axum admin API routers, session/CSRF middleware, audit logging, live SSE events.
- `src/background/` — Supervised cancellable background workers (batched log flusher, recovery, refresh, health probes, rollup/retention, WAL maintenance).
- `src/static_assets.rs` — `rust-embed` static file handler & SPA fallback.
- `migrations/` — Embedded SQLx SQLite migrations.
- `web/` — React + TypeScript + Tailwind CSS v4 admin dashboard (built into `web/dist/`).
- `tests/` — Deterministic integration tests with mock upstream servers.
- `benches/` — Performance benchmarks.
- `deploy/` & `scripts/` — Docker, Compose, systemd, Caddy, install/upgrade/backup/restore scripts.

## Engineering Rules

1. **Never hold locks or DB transactions across `.await` points doing network I/O.** Use `ArcSwap` snapshots and RAII `KeyPermit` atomics.
2. **Never silently fail over mid-stream.** Failover is only permitted before the first meaningful SSE event is committed to the client.
3. **Never log plaintext API keys, passwords, session tokens, Authorization headers, or prompt bodies.**
4. **Never retry `CLIENT_ERROR` (4xx validation errors).**
5. **Preserve unknown JSON fields** in proxy requests and responses unless explicit protocol translation is configured.
6. **Keep SSRF protection enabled by default**; tests targeting local mock servers explicitly enable `allow_private_upstreams = true` in test config.
7. **Update frontend & backend together** — build `web/` before building the release binary so `rust-embed` bundles the latest dashboard.

## Verification Commands

```bash
# Frontend checks and production build
cd web && npm run typecheck && npm run build

# Rust formatting, lints, tests, and benchmark compilation
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench --no-run
```
