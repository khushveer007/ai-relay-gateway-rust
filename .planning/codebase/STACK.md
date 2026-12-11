---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# Technology Stack

**Analysis Date:** 2026-12-10

## Languages

**Primary**

- Rust 2021, with a declared minimum compiler version of 1.89. The `ai-relay-gateway` binary owns the CLI and server startup. The `ai_relay_gateway` library exposes the router and shared application modules. `Cargo.toml`, `src/main.rs`, `src/lib.rs`
- TypeScript 5.9.3 locked (`^5.8.3` declared), including TSX for the admin SPA. Type checking uses strict mode, ES2022, and bundler module resolution. `web/package.json`, `web/package-lock.json`, `web/tsconfig.json`, `web/src/main.tsx`

**Secondary**

- CSS with Tailwind CSS v4 and HTML for the dashboard, SQL for the SQLite schema and migrations, and Bash for deployment and operations. `web/src/index.css`, `web/index.html`, `migrations/0001_init.sql`, `migrations/0002_enable_image_formats.sql`, `scripts/install.sh`, `scripts/backup.sh`

## Runtime

**Environment**

- The server is a single Rust executable. Tokio 1.54.1 runs the Axum HTTP listener, upstream I/O and background workers. The executable serves the dashboard on the same origin as the API. `Cargo.lock`, `src/main.rs`, `src/state.rs`, `src/lib.rs`, `src/static_assets.rs`
- Node.js 22 is the frontend build runtime used by CI, release builds, and the Docker frontend stage. The production image contains the Rust binary and its embedded assets. `Dockerfile`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`

**Package Manager**

- Cargo ships with the Rust toolchain. CI and releases select stable Rust, and `Cargo.lock` records dependency resolutions. `Cargo.toml`, `Cargo.lock`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`
- npm runs with Node.js 22 in CI, with the npm version inherited from that installation. Use `npm ci` from `web/` to install the package-lock v3 dependency set. `web/package.json`, `web/package-lock.json`, `.github/workflows/ci.yml`

## Frameworks

**Core**

- Axum 0.8.9, Tower 0.5.3, and Tower HTTP 0.6.11 provide routing, middleware, CORS, body limits, HTTP tracing, and response headers for the gateway and admin API. `Cargo.lock`, `src/lib.rs`, `src/admin/mod.rs`
- React and React DOM 19.3.1 power the dashboard. The SPA mounts with `createRoot`, selects views through the URL hash, and calls the admin API through browser Fetch and EventSource. `web/package-lock.json`, `web/src/main.tsx`, `web/src/App.tsx`, `web/src/lib/api.ts`
- Tailwind CSS 4.3.5 uses its Vite plugin and the shared styles and UI components. `web/package-lock.json`, `web/vite.config.ts`, `web/src/index.css`, `web/src/components/ui.tsx`

**Testing**

- Cargo's built-in harness runs Rust unit tests. `#[tokio::test]` covers async integration scenarios with temporary SQLite databases, Axum mock upstreams, and Tower `ServiceExt`. `Cargo.toml`, `tests/integration.rs`, `src/proxy/sse.rs`
- Criterion 0.5.1 benchmarks routing, key selection, payload handling, and SSE with Tokio support. `Cargo.toml`, `Cargo.lock`, `benches/gateway_bench.rs`
- The frontend verification scripts run `tsc --noEmit` and `vite build`. `.github/workflows/ci.yml`, `web/package.json`

**Build/Dev**

- Vite 6.4.6 with `@vitejs/plugin-react` 4.7.0 builds the dashboard into `web/dist/`, disables production source maps, and splits React, charts, and icons into separate chunks. The dev server on port 5173 proxies `/api`, `/v1`, `/healthz`, and `/readyz` to the local gateway on port 8080. `web/package-lock.json`, `web/vite.config.ts`
- Both Vite and TypeScript resolve `@/` imports against `web/src/`. `web/vite.config.ts`, `web/tsconfig.json`
- Rust CI checks formatting with rustfmt, runs Clippy across all targets with warnings treated as errors, runs tests, and compiles benchmarks. RustSec Audit Check uses `.cargo/audit.toml`. `.github/workflows/ci.yml`, `.cargo/audit.toml`, `AGENTS.md`

## Key Dependencies

**Critical**

- Reqwest 0.12.28 uses Rustls with HTTP/2, streaming, JSON, gzip, Brotli, and deflate features. `UpstreamClient` shares a connection pool, uses the gateway DNS resolver, and disables redirect following. `Cargo.toml`, `Cargo.lock`, `src/upstream/mod.rs`, `src/security/mod.rs`
- SQLx 0.8.6 connects to bundled SQLite through a bounded Tokio pool with WAL, foreign keys, and automatic embedded migrations. Add a new numbered migration for schema changes and keep released migrations immutable. `Cargo.toml`, `Cargo.lock`, `.cargo/audit.toml`, `src/db/mod.rs`, `migrations/`, `AGENTS.md`
- `serde` 1.0.229 and `serde_json` 1.0.157 handle API types, configuration bundles, and structured JSON. The proxy uses `bytes` 1.12.2 to rewrite model spans while preserving unrelated JSON fields and multipart file parts during passthrough. `Cargo.lock`, `src/admin/providers.rs`, `src/db/mod.rs`, `src/proxy/formats.rs`
- `aes-gcm` 0.10.3 encrypts upstream provider keys with AES-256-GCM. `argon2` 0.5.3 verifies admin passwords, while the `sha2` 0.10 dependency supplies SHA-256 for gateway key and session token hashes. `Cargo.toml`, `Cargo.lock`, `src/crypto.rs`, `src/proxy/forward.rs`, `src/admin/mod.rs`

**Infrastructure**

- `arc-swap` 1.9.5 and `dashmap` 6.2.1 support configuration snapshots and concurrent runtime state. Use snapshots and RAII permits for proxy operations so database transactions and locks stay outside upstream network I/O. `Cargo.lock`, `src/domain/runtime.rs`, `src/state.rs`, `AGENTS.md`
- `tracing` 0.1.44 and `tracing-subscriber` 0.3.23 provide compact text and JSON logs. Clap 4.6.10 parses CLI commands, and `dotenvy` 0.15.7 loads optional local environment configuration. `Cargo.lock`, `src/main.rs`
- `rust-embed` 8.14.0 and `mime_guess` 2.0.5 serve the SPA and its compiled assets. `Cargo.lock`, `src/static_assets.rs`
- Recharts 2.15.4 renders analytics and overview charts. Lucide React 0.511.0 supplies icons, and `clsx` 2.1.1 with `tailwind-merge` 3.7.3 composes component classes. `web/package-lock.json`, `web/src/pages/AnalyticsPage.tsx`, `web/src/pages/OverviewPage.tsx`, `web/src/components/ui.tsx`

## Configuration

**Environment**

- `AppConfig::from_env` validates startup settings. Set `ENCRYPTION_KEY` and prefer `ADMIN_PASSWORD_HASH` for the admin login. The executable also accepts `ADMIN_PASSWORD` and hashes it at startup. `src/config.rs`, `src/main.rs`
- Native defaults are `127.0.0.1:8080`, `./data/gateway.db`, and 16 database connections, clamped to 2–64 when configured. Non-loopback binding requires explicit `ALLOW_PUBLIC_BIND`. `ALLOW_PRIVATE_UPSTREAMS` defaults to false. `src/config.rs`
- Runtime settings such as retry budgets, refresh intervals, and retention persist in SQLite and reload into the in-memory configuration snapshot after admin updates. `src/admin/ops.rs`, `src/db/mod.rs`, `src/state.rs`

**Build**

- Build the dashboard with `npm ci`, `npm run typecheck`, and `npm run build` from `web/` before running `cargo build --release --bin ai-relay-gateway` from the repository root. The Rust build embeds `web/dist/`. `web/package.json`, `web/vite.config.ts`, `src/static_assets.rs`, `AGENTS.md`
- The Cargo release profile uses optimization level 3, thin LTO, one codegen unit, stripped symbols, and abort-on-panic. The Dockerfile builds the dashboard with Node 22 Alpine and the binary with Rust 1 on Debian Bookworm. `Cargo.toml`, `Dockerfile`

## Platform Requirements

**Development**

- Use Rust and Cargo with rustfmt and Clippy, a native toolchain for building bundled SQLite, and Node.js 22 with npm for the dashboard. CI runs this combination on Ubuntu. `Cargo.toml`, `.cargo/audit.toml`, `.github/workflows/ci.yml`, `Dockerfile`
- Use the Vite dev server alongside a local gateway for browser development. Integration tests use temporary databases and loopback mock servers with explicit opt-in to private upstreams. `web/vite.config.ts`, `tests/integration.rs`, `src/config.rs`, `AGENTS.md`

**Production**

- Release artifacts target Linux GNU x86_64 and AArch64. The container targets Linux amd64 and arm64 using Debian Bookworm slim, CA certificates, a non-root `gateway` user, and a persistent `/data` volume. `Dockerfile`, `docker-compose.yml`, `.github/workflows/release.yml`
- Native Linux deployment uses a systemd service and a writable database directory. Docker Compose supports a loopback-published gateway and an optional Caddy HTTPS profile. Keep release builds and publication in GitHub Actions. `deploy/ai-relay-gateway.service`, `docker-compose.yml`, `deploy/Caddyfile`, `.github/workflows/release.yml`, `AGENTS.md`

---

*Stack analysis: 2026-12-10*
