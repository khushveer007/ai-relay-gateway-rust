---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# External Integrations

**Analysis Date:** 2026-12-10

## APIs & External Services

**AI clients and upstream inference**

- The gateway exposes Anthropic Messages and token counting, OpenAI Chat Completions and Responses, and OpenAI image generation and edits. `GET /v1/models` is assembled from configured aliases and cached model IDs available through the caller's allowed routes. Client integrations use the gateway base URL and a gateway API key. `src/lib.rs`, `src/proxy/formats.rs`, `src/proxy/forward.rs`, `README.md`
- Operators configure HTTP(S) upstream base URLs, wire formats, keys, model maps, and extra headers through the admin API or Providers page. Inference uses the shared Reqwest client with Rustls. The gateway replaces client credentials with the selected provider key, sends it as a bearer token, and also sets `x-api-key` for Anthropic format. `src/admin/providers.rs`, `web/src/pages/ProvidersPage.tsx`, `src/upstream/mod.rs`, `src/proxy/formats.rs`, `src/proxy/forward.rs`
- Passthrough preserves protocol payloads apart from targeted changes such as model remapping. Opt-in translation adapts requests between OpenAI Chat and Anthropic Messages when the provider lacks the client's format. Successful response bodies and SSE events follow the upstream format. `src/domain/routing.rs`, `src/proxy/formats.rs`, `src/proxy/forward.rs`
- Keep URL validation and private-network protections enabled by default. The HTTP client uses `SafeDnsResolver` and disables redirects. Preserve multipart image file parts, and restrict SSE failover to the period before the first meaningful event is committed. `src/security/mod.rs`, `src/config.rs`, `src/upstream/mod.rs`, `src/proxy/formats.rs`, `src/proxy/sse.rs`, `AGENTS.md`

**Provider management**

- Model discovery and health checks use upstream `GET /v1/models`. Key validation sends a small request using one of the provider's supported text formats. These calls use the provider's configured key and headers. `src/upstream/mod.rs`, `src/admin/providers.rs`, `src/background/mod.rs`
- Balance checks can use OpenAI-compatible dashboard subscription and usage endpoints or a configured endpoint and JSON field. Providers can also disable balance checks. `src/upstream/mod.rs`, `src/db/models.rs`, `src/admin/providers.rs`

**Pricing catalogs**

- LiteLLM supplies a public JSON pricing catalog through `raw.githubusercontent.com`. OpenRouter supplies a public catalog through `GET https://openrouter.ai/api/v1/models`. Fetches use the shared Reqwest client and send a versioned user agent without provider credentials. `src/background/mod.rs`, `src/domain/pricing.rs`
- The authenticated `POST /api/admin/prices/sync` endpoint selects a catalog. Hourly database maintenance checks the last successful sync and attempts LiteLLM when at least 24 hours have elapsed. Catalog updates preserve manual pricing overrides. `src/admin/prices.rs`, `src/background/mod.rs`, `src/domain/pricing.rs`

## Data Storage

**Databases**

- SQLite is the persistent store for providers, encrypted provider keys, hashed gateway keys, routes, sessions, pricing, settings, request logs, audit records, and rollups. `DATABASE_PATH` selects the file, and `DB_MAX_CONNECTIONS` controls the SQLx connection pool. Open the pool through `init_pool` to apply WAL, foreign keys, and embedded migrations consistently. `src/config.rs`, `src/db/mod.rs`, `migrations/0001_init.sql`
- `import-legacy` reads a local SQLite export from Cloudflare D1 through a read-only SQLx connection. The importer copies supported configuration into the gateway database. `src/main.rs`, `src/db/mod.rs`

**File Storage**

- Local filesystem and container volume. The CLI writes consistent SQLite snapshots via `VACUUM INTO` and portable JSON configuration bundles. Protected admin endpoints download either format and accept JSON configuration restores. Docker Compose persists the database under `/data`. `src/db/mod.rs`, `src/main.rs`, `src/admin/ops.rs`, `Dockerfile`, `docker-compose.yml`
- Native operations scripts keep timestamped SQLite and JSON backups in `/var/lib/ai-relay-gateway/backups` by default and apply local retention. Treat both formats as sensitive because they include configuration and key material in stored form. `scripts/backup.sh`, `scripts/restore.sh`, `src/db/mod.rs`

**Caching**

- The gateway uses an in-process `ArcSwap` configuration snapshot with concurrent runtime state. Provider model lists and balances persist in SQLite and refresh through background workers. The SPA serves hashed assets with immutable browser caching and serves the entry document with `no-store`. `src/domain/runtime.rs`, `src/state.rs`, `src/background/mod.rs`, `src/db/mod.rs`, `src/static_assets.rs`

## Authentication & Identity

**Auth Provider**

- Local admin authentication uses an Argon2id password hash and expiring SQLite-backed sessions. The browser receives an HttpOnly, SameSite=Strict `gw_session` cookie with configurable `Secure` behavior. Protected admin mutations require JSON and a session-bound `x-csrf-token`. Login attempts and protected mutations are rate-limited. `src/config.rs`, `src/crypto.rs`, `src/admin/mod.rs`, `src/db/mod.rs`, `web/src/lib/api.ts`
- API clients present a gateway key through `Authorization: Bearer`, `x-api-key`, or `api-key`. The gateway authenticates by SHA-256 hash against enabled keys and applies configured route, rate, and concurrency limits. Upstream provider keys are separate, encrypted at rest, and decrypted for forwarding and management calls. `src/proxy/formats.rs`, `src/proxy/forward.rs`, `src/admin/routing.rs`, `src/admin/providers.rs`, `src/crypto.rs`, `src/upstream/mod.rs`

## Monitoring & Observability

**Error Tracking**

- The local dashboard exposes request outcomes, provider health, circuit state, and operational checks. External error tracking is not detected. `src/admin/ops.rs`, `src/proxy/forward.rs`, `web/src/pages/HealthPage.tsx`, `Cargo.toml`, `web/package.json`

**Logs**

- `tracing` and Tower HTTP emit service and HTTP logs. `LOG_FORMAT` selects compact text or JSON, and `RUST_LOG` controls filtering. Keep credentials, authorization headers, and prompt bodies out of log output. `src/main.rs`, `src/lib.rs`, `src/upstream/mod.rs`, `AGENTS.md`
- Request metadata, usage, latency, attempts, and cost go through a bounded queue and batched SQLite writer. Admin actions are audited in SQLite, and the dashboard subscribes to request and key state events with `GET /api/admin/events`. `src/proxy/forward.rs`, `src/state.rs`, `src/background/mod.rs`, `src/db/mod.rs`, `src/admin/ops.rs`, `web/src/App.tsx`
- `GET /healthz` reports process liveness, with `GET /api/health` as an alias. `GET /readyz` queries SQLite and reports the loaded configuration version and provider count. The container health check uses `/healthz`. `src/lib.rs`, `Dockerfile`, `docker-compose.yml`

## CI/CD & Deployment

**Hosting**

- Self-hosted Linux binary under systemd or a Docker Compose service. The optional Compose `https` profile uses Caddy 2 for TLS termination and sets `flush_interval -1` for SSE. Caddy manages certificate issuance and renewal with a configured public domain. `deploy/ai-relay-gateway.service`, `Dockerfile`, `docker-compose.yml`, `deploy/Caddyfile`, `scripts/deploy-ubuntu.sh`

**CI Pipeline**

- GitHub Actions CI runs on pull requests and pushes to `main`. It builds the dashboard with Node 22, shares `web/dist` with the Rust job, runs format, lint, test, and benchmark checks, and runs a RustSec dependency audit. `.github/workflows/ci.yml`, `.cargo/audit.toml`
- GitHub Actions publishes Linux x86_64 and AArch64 binaries to GitHub Releases and multi-arch images to GitHub Container Registry (`ghcr.io`). Releases start from a `v*` tag, manual workflow dispatch, or a qualifying merged pull request labeled `release:patch`, `release:minor`, or `release:major`. `.github/workflows/release.yml`, `AGENTS.md`

## Environment Configuration

**Required env vars**

- `ENCRYPTION_KEY` supplies the provider-key encryption secret. `ADMIN_PASSWORD_HASH` supplies the preferred Argon2id PHC password hash. `ADMIN_PASSWORD` is the supported startup fallback and is hashed in memory. `src/config.rs`, `src/main.rs`, `src/crypto.rs`
- Set `DATABASE_PATH` and `DB_MAX_CONNECTIONS` for storage, and `GATEWAY_HOST`, `GATEWAY_PORT`, and `ALLOW_PUBLIC_BIND` for listener configuration as needed. `COOKIE_SECURE`, `SESSION_TTL_SECS`, `TRUST_PROXY_HEADERS`, `ALLOW_PRIVATE_UPSTREAMS`, `CORS_ALLOWED_ORIGINS`, `MAX_PROXY_BODY_BYTES`, and `MAX_ADMIN_BODY_BYTES` configure the relevant HTTP controls. `GATEWAY_DOMAIN` and `GATEWAY_UPSTREAM` are Caddy settings. `src/config.rs`, `src/lib.rs`, `docker-compose.yml`, `deploy/Caddyfile`

**Secrets location**

- Inject startup secrets through the process environment or a local `.env` file. Compose references `.env`, and the native unit references `/etc/ai-relay-gateway/gateway.env`. Enter provider credentials through the protected admin interface and keep the encryption key in deployment configuration. `src/main.rs`, `docker-compose.yml`, `deploy/ai-relay-gateway.service`, `src/admin/providers.rs`

## Webhooks & Callbacks

**Incoming**

- No webhook receiver or external identity callback detected in the route registration. `src/lib.rs`, `src/admin/mod.rs`, `src/admin/ops.rs`

**Outgoing**

- No webhook dispatcher detected. The admin event feed is a browser-initiated SSE connection. `src/state.rs`, `src/background/mod.rs`, `src/upstream/mod.rs`, `src/admin/ops.rs`, `web/src/App.tsx`

---

*Integration audit: 2026-12-10*
