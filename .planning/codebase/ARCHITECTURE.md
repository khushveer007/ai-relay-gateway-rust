---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
<!-- refreshed: 2026-12-10 -->
# Architecture

**Analysis Date:** 2026-12-10

## System Overview

```text
API clients                               Admin browser
  │ /v1/*                                   │ SPA assets from src/static_assets.rs
  │                                         │ /api/admin/* JSON and admin SSE
  └────────────────► Axum router ◄──────────┘
                     src/lib.rs
                       │
          ┌────────────┴───────────────┐
          ▼                            ▼
  Proxy orchestration            Admin feature routers
  src/proxy/forward.rs           src/admin/mod.rs
          │                            │
          │       Shared AppState      │
          ├──────► src/state.rs ◄──────┤
          │          ▲         │       │
          │     Tokio workers  ▼       │
          │     src/background/mod.rs  │
          │                    SQLite  │
          │              src/db/mod.rs │
          ▼                            ▼
  Shared HTTP client and provider management calls
  src/upstream/mod.rs → external model providers
```

## Component Responsibilities

| Component | Responsibility | File |
|-----------|----------------|------|
| CLI and process lifecycle | Parse commands, initialize tracing and storage, start the HTTP listener, and drain workers on shutdown. | `src/main.rs` |
| HTTP router and assets | Mount the proxy, admin API and probes. Serve built dashboard files and the SPA fallback. | `src/lib.rs`, `src/static_assets.rs` |
| Proxy | Authenticate gateway keys, choose a route and provider key, forward requests, and manage retries and response commitment. | `src/proxy/forward.rs` |
| Wire protocol | Detect formats, rewrite model fields, construct forwarding headers, and peek at SSE and capture token usage. | `src/proxy/formats.rs`, `src/proxy/sse.rs` |
| Routing and pricing policy | Match model globs and map aliases, resolve routes and prices, classify failures, and compute captured costs. | `src/domain/model_map.rs`, `src/domain/routing.rs`, `src/domain/error_rules.rs`, `src/domain/pricing.rs` |
| Shared application state | Provide the pool, HTTP client, rate limiters, channels, and cancellation token. Reload runtime configuration after persistent writes. | `src/state.rs`, `src/domain/runtime.rs` |
| Admin control plane | Compose feature routers with session and CSRF middleware. Manage providers, keys, routes, pricing, settings, logs, and backups. | `src/admin/mod.rs`, `src/admin/providers.rs`, `src/admin/routing.rs`, `src/admin/prices.rs`, `src/admin/ops.rs` |
| Persistence | Initialize SQLite WAL, run embedded migrations, load snapshots, persist telemetry and sessions, and handle backup and import. | `src/db/mod.rs`, `src/db/models.rs`, `migrations/0001_init.sql` |
| Outbound transport and security | Share a Rustls HTTP client with connection pooling and guarded DNS. Encapsulate model discovery, balance checks, and key and health probes. | `src/upstream/mod.rs`, `src/security/mod.rs`, `src/crypto.rs` |
| Background work | Batch request logs and schedule key recovery, provider cache refreshes, health checks, pricing sync, retention, and WAL maintenance. | `src/background/mod.rs` |
| Dashboard | Render the app shell, sign-in flow, hash-based navigation, and page-local management and reporting views. | `web/src/main.tsx`, `web/src/App.tsx`, `web/src/pages/`, `web/src/lib/api.ts` |

## Pattern Overview

**Overall** — A modular monolith. One Axum/Tokio process serves the proxy and admin control plane, embeds the built dashboard, and owns local SQLite persistence. The library also exposes the router and state so integration tests exercise production wiring. `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/static_assets.rs`, `tests/integration.rs`

**Key Characteristics**

- Read routing and pricing configuration from an in-memory snapshot on the proxy path. Keep persistent configuration edits in SQLite and explicitly publish them through `AppState::reload_config`. `src/proxy/forward.rs`, `src/state.rs`, `src/db/mod.rs`
- Keep credential scopes distinct. Gateway credentials authorize client proxy access, provider credentials authorize outbound requests, and browser sessions authorize admin actions. `src/proxy/forward.rs`, `src/admin/providers.rs`, `src/admin/routing.rs`, `src/admin/mod.rs`
- Keep proxy SSE and admin SSE separate. Proxy SSE forwards upstream response bytes. Admin SSE carries typed event envelopes from a process-local broadcast channel. `src/proxy/forward.rs`, `src/admin/ops.rs`, `src/state.rs`

## Layers

| Layer | Owns | Depends on | Used by |
|-------|------|------------|---------|
| Process and HTTP composition (`src/main.rs`, `src/lib.rs`, `src/static_assets.rs`) | Entrypoints, routing, probes, asset fallback and HTTP middleware | CLI config, application state, proxy/admin handlers and embedded assets | External clients, browsers and integration tests |
| Proxy and protocol adapters (`src/proxy/`) | Attempt sequencing, payload and header handling, streaming and request log assembly | Domain policies, shared state, outbound HTTP and request limits | `/v1/*` handlers |
| Domain and runtime (`src/domain/`) | Routing, model maps, classifier, retry accounting, key/circuit state and pricing | Typed configuration and model definitions in `src/db/mod.rs` and `src/db/models.rs` | Proxy, admin, workers and storage snapshot assembly |
| Persistence (`src/db/`, `migrations/`) | SQLite schema, pool, shared queries, configuration loading, data lifecycle | SQLx, shared models, pricing index construction and crypto helpers | CLI, state, admin routes and workers |
| Admin and jobs (`src/admin/`, `src/background/`) | Protected management actions, operational reads and periodic maintenance | Shared state, SQLx, domain policy and upstream adapter | Dashboard, CLI serve lifecycle and manual maintenance endpoints |
| Transport and security (`src/upstream/mod.rs`, `src/security/mod.rs`, `src/crypto.rs`) | Shared HTTP connections, upstream helpers, URL/DNS policy, limits and cryptography | Reqwest, Rustls, provider models and operating system facilities | Proxy, admin, state, maintenance and CLI |
| Browser (`web/src/App.tsx`, `web/src/pages/`, `web/src/lib/`) | Client state, session bootstrap, administrative views and typed API requests | React, shared UI, same-origin JSON and admin SSE | Operators |

## Data Flow

### Primary Request Path

1. `build_router` sends `/v1/{*path}` to `handle_proxy`. The handler detects the wire format, loads one full configuration snapshot, authenticates the gateway key by hash, and applies configured gateway-key limits. `src/lib.rs:108`, `src/proxy/forward.rs:184`, `src/proxy/forward.rs:199`
2. The handler buffers body-bearing requests up to the configured limit and extracts the top-level JSON model or multipart model field. It resolves a key-bound route first, then an ordered non-default model-pattern match, then the default route. It filters the ordered provider chain by enabled state, compatible format, and model allowlist. `src/proxy/forward.rs:278`, `src/proxy/forward.rs:303`, `src/proxy/formats.rs:190`, `src/domain/routing.rs:9`, `src/domain/routing.rs:34`
3. For each eligible provider, acquire a circuit permit and order usable keys by the provider's sequential, round-robin, or weighted strategy. Map the model and prepare the body once per provider. The native path preserves the body outside the targeted rewrite. Explicit request translation is scoped to OpenAI Chat and Anthropic. `src/proxy/forward.rs:364`, `src/proxy/forward.rs:389`, `src/domain/runtime.rs:492`, `src/proxy/formats.rs:207`, `src/proxy/formats.rs:496`
4. Validate the outbound destination, then acquire a per-key permit and send through the shared client. Bound attempts with the request deadline, retry budget and jittered backoff. The error classifier determines whether to return a client error, rotate keys, or move to the next provider. `src/proxy/forward.rs:431`, `src/proxy/forward.rs:438`, `src/proxy/forward.rs:814`, `src/domain/error_rules.rs:194`, `src/upstream/mod.rs:53`
5. For a buffered success, inspect for an embedded error, capture optional token usage and pricing, and send the original response bytes with filtered headers. The dedicated `GET /v1/models` handler authenticates separately and builds its model list locally from configured routes and enabled providers. `src/proxy/forward.rs:685`, `src/proxy/forward.rs:729`, `src/proxy/forward.rs:115`, `src/proxy/formats.rs:112`

### Proxy Streaming and Request Telemetry

1. Peek at upstream SSE before committing the downstream response. The peeker decodes fragmented UTF-8, examines the first meaningful event, and bounds probing by time and bytes. Recognized early errors enter normal failure classification. `src/proxy/sse.rs:130`, `src/proxy/forward.rs:598`
2. The streaming task sends the buffered prefix and remaining bytes through a bounded channel while it owns the `KeyPermit`. A failed downstream send or upstream idle timeout ends the relay and releases the permit. After committing to the client, end on stream failure without switching providers. `src/proxy/forward.rs:668`, `src/proxy/forward.rs:991`, `src/domain/runtime.rs:118`, `AGENTS.md`
3. Stream completion records usage and cost when available. `enqueue_log` broadcasts the request-log event and separately attempts to queue the row for batched SQLite persistence. Admin log and stats reads query the stored `request_logs`. `src/proxy/forward.rs:1085`, `src/state.rs:102`, `src/background/mod.rs:82`, `src/admin/ops.rs:173`, `src/admin/ops.rs:289`

### Dashboard Session, Reads, and Mutations

1. `serve_dashboard` serves `web/dist/` assets and falls back to `index.html` for SPA paths. `web/index.html` loads React's mount point, and `main.tsx` renders `App` under the toast provider. The app maps the URL hash to a page and calls `/api/admin/session` on mount. `src/static_assets.rs:6`, `web/index.html`, `web/src/main.tsx:7`, `web/src/App.tsx:72`, `web/src/App.tsx:116`
2. The login handler rate-limits failures and checks the password with Argon2id on Tokio's blocking pool. It creates a SQLite session, sets an `HttpOnly` and `SameSite=Strict` cookie, and returns a session-bound CSRF token. `App` keeps the CSRF token in the API module's memory. The API wrapper applies it on mutations and sends the shell to sign-in on subsequent unauthorized API responses. `src/admin/mod.rs:124`, `src/admin/mod.rs:141`, `web/src/App.tsx:165`, `web/src/lib/api.ts:299`
3. Pages manage their own data, forms, and loading state and call the relative JSON API. Protected routes look up the session and check content type, CSRF, and rate limits for mutations. For a configuration write, follow the route-create pattern of validating input, updating related rows and the config version in one transaction, committing, reloading state, and recording an audit entry. `web/src/pages/RoutesPage.tsx`, `web/src/lib/api.ts:310`, `src/admin/mod.rs:268`, `src/admin/routing.rs:72`
4. The signed-in shell opens `/api/admin/events`. The server subscribes to the state broadcast channel and emits named events with keepalives. The shell passes up to 100 recent live logs to the log page, which merges them with paginated history by request ID. Log and key-status events also increment the overview refresh counter. `src/admin/ops.rs:722`, `web/src/App.tsx:132`, `web/src/pages/LogsPage.tsx:66`, `web/src/pages/OverviewPage.tsx:62`

**State Management**

- SQLite owns durable routes, configuration, provider and gateway-key records, prices, request logs, cost rollups, audit records, and admin sessions. `migrations/0001_init.sql`, `src/db/mod.rs`
- `RuntimeState` owns an `ArcSwap<ConfigSnapshot>` plus process-local key health and concurrency, provider circuits, rotation cursors, and retry accounting. Reload builds a fresh snapshot from SQLite and reconciles key and circuit maps before publishing it. `src/domain/runtime.rs:416`, `src/domain/runtime.rs:451`, `src/state.rs:56`
- The browser shell owns auth status, theme, selected view, and live event state. Pages own their forms and query results. The shell stores theme preference in local storage. `web/src/App.tsx:77`, `web/src/pages/RoutesPage.tsx`, `web/src/pages/LogsPage.tsx`

## Key Abstractions

| Abstraction | Purpose and use | File |
|-------------|-----------------|------|
| `AppConfig`, `AppState` | Separate startup environment config from cloned handles to storage, runtime, outbound transport, limits, channels, and shutdown. | `src/config.rs`, `src/state.rs` |
| `ConfigSnapshot` | Treat configuration as a versioned read model with ordered routes and rules, grouped provider keys, hashed gateway-key lookups, and a pricing index. | `src/db/mod.rs:18`, `src/db/mod.rs:76` |
| `KeyPermit`, `CircuitPermit`, `RetryBudget` | Limit concurrent provider-key use, settle or release half-open circuit probes, and meter additional attempts across requests. | `src/domain/runtime.rs:118`, `src/domain/runtime.rs:189`, `src/domain/runtime.rs:333` |
| `WireFormat`, `RequestModelSpan`, `UsageTap` | Keep format matching, targeted body edits, and usage extraction explicit at the protocol boundary. | `src/db/models.rs`, `src/proxy/formats.rs`, `src/proxy/sse.rs` |
| `PriceIndex`, `PriceResolution`, `CapturedPrice` | Resolve effective prices for upstream models and capture request cost in integer nano-USD with pricing provenance. | `src/domain/pricing.rs` |
| `AdminResult`, `ApiError`, `*DTO` | Keep HTTP error conversion on the Rust side and transport errors and response typing in the browser client. | `src/admin/mod.rs`, `web/src/lib/api.ts` |

## Entry Points

- **Server and CLI** — `main` defaults to `serve`. Operational subcommands cover password hashing, migration, encryption-key rotation, backup, restore, and legacy SQLite import. `serve` initializes the migrated pool and application state, starts workers and Axum, then cancels and drains workers before closing the pool. `src/main.rs:29`, `src/main.rs:108`, `src/main.rs:207`, `src/db/mod.rs:32`
- **HTTP** — `build_router` mounts `/v1/models`, the `/v1/*` proxy, `/api/admin`, and the public `/healthz`, `/readyz`, and `/api/health` probes. Readiness checks SQLite connectivity and reports snapshot version and provider count. Unmatched API paths get JSON 404s. `src/lib.rs:29`, `src/lib.rs:38`, `src/lib.rs:65`
- **Scheduled and manual jobs** — `spawn_background_services` starts the log writer unconditionally and starts periodic workers when enabled. The admin operations router also exposes a manual maintenance action. `src/background/mod.rs:57`, `src/background/mod.rs:571`, `src/admin/ops.rs:702`
- **Browser** — Vite builds `web/index.html` and `web/src/main.tsx` into the dashboard assets consumed by Rust. In development, Vite proxies API and probe traffic to the local backend. `web/index.html`, `web/src/main.tsx`, `web/vite.config.ts`, `src/static_assets.rs`

## Architectural Constraints

- **Threading** — Axum handlers, stream relays, and workers run as Tokio tasks. Offload password verification to `spawn_blocking`. Release locks and database transactions before awaiting network I/O, and use RAII for concurrency and half-open probe ownership. `src/main.rs:108`, `src/admin/mod.rs:165`, `src/domain/runtime.rs:189`, `src/proxy/forward.rs:1029`, `AGENTS.md`
- **Shared state** — Access process-scoped state via `AppState` and clone owned handles for spawned work. The classifier also uses a process-local compiled-regex cache, and the browser API module holds the CSRF token and unauthorized callback for its page lifetime. `src/state.rs:17`, `src/domain/error_rules.rs:23`, `web/src/lib/api.ts:299`
- **Module coupling** — `src/db/mod.rs` constructs the domain `PriceIndex`, while routing/runtime policy consumes database models and `ConfigSnapshot`. Keep new shared policy in the domain modules and keep HTTP and SQL orchestration at their respective boundaries. `src/db/mod.rs`, `src/domain/pricing.rs`, `src/domain/routing.rs`, `src/domain/runtime.rs`
- **Wire compatibility** — Preserve unfamiliar JSON data and multipart file bytes on the native path. When a format takes over a formerly shared path, add an idempotent migration for compatible providers and align backend defaults and the provider form. `src/proxy/formats.rs`, `src/db/models.rs`, `migrations/0002_enable_image_formats.sql`, `src/admin/providers.rs`, `web/src/pages/ProvidersPage.tsx`, `AGENTS.md`
- **Packaging** — Build the web dashboard before compiling the release binary so `rust-embed` packages the current files. GitHub Actions owns release builds and publication. `src/static_assets.rs`, `Dockerfile`, `.github/workflows/release.yml`, `AGENTS.md`

## Anti-Patterns

### Retrying after the downstream SSE response starts

**What happens** — Stream errors can still arise during the relay after a successful initial peek. **Why it is wrong** — Retrying at that point would splice a second provider's output into an already-committed response. **Do this instead** — Classify failures in the peek branch and end the committed relay on idle timeout, read error, or disconnect. `src/proxy/forward.rs:598`, `src/proxy/forward.rs:1048`, `AGENTS.md`

### Parsing complete image responses for token accounting

**What happens** — Buffered success handling inspects candidate JSON error shapes and can tap usage for text protocols. **Why it is wrong** — Sending large image payloads through that full parsing path adds work without yielding token accounting. **Do this instead** — Preserve the image `data` fast path and the image-format usage bypass, and avoid UTF-8 conversion for non-object bodies. `src/proxy/formats.rs:430`, `src/proxy/forward.rs:710`, `src/proxy/forward.rs:747`, `AGENTS.md`

### Treating live request logs as durable acknowledgments

**What happens** — The server broadcasts before queueing a log row and drops the row if the bounded queue cannot accept it. **Why it is wrong** — The UI can observe a row before SQLite makes it queryable. **Do this instead** — Read durable history from the paginated logs endpoint and merge live events by request ID. `src/state.rs:102`, `src/background/mod.rs:82`, `src/admin/ops.rs:173`, `web/src/pages/LogsPage.tsx:66`

## Error Handling

**Strategy** — Convert errors at the owning boundary. CLI startup and database operations provide contextual Rust errors, admin handlers produce status-coded JSON, and the proxy uses format-native gateway errors or forwards terminal upstream client errors. `src/main.rs`, `src/db/mod.rs`, `src/admin/mod.rs:26`, `src/proxy/formats.rs:462`, `src/proxy/forward.rs:826`

- `CLIENT_ERROR` returns immediately. Credential exhaustion, invalid credentials, and rate limits can update key state and rotate within the provider. Upstream errors can update the provider circuit and advance to the next provider. `src/proxy/forward.rs:826`, `src/proxy/forward.rs:863`, `src/proxy/forward.rs:890`, `src/domain/runtime.rs:545`
- Keep outbound failure classification and admin error presentation separate. Use `AdminResult` for handlers and let `ApiError` preserve HTTP status for the dashboard. Present operator feedback with the shared toast components or the sign-in form's error state. `src/admin/mod.rs:26`, `web/src/lib/api.ts:291`, `web/src/components/ui.tsx`, `web/src/App.tsx:165`

## Cross-Cutting Concerns

- **Logging** uses `tracing` with configurable output, a Tower HTTP trace layer, batched request metadata, and explicit admin audits. Keep plaintext credentials, authorization headers, session tokens, and prompt bodies out of logs. `src/main.rs:89`, `src/lib.rs:138`, `src/state.rs:102`, `src/db/mod.rs:475`, `src/crypto.rs`, `AGENTS.md`
- **Validation** happens at the HTTP boundary through request limits, typed inputs, and feature-specific checks. Validate upstream destinations both in configuration and on use. Keep restricted destinations blocked by default and reuse the shared client with its guarded DNS resolver and redirects disabled. `src/lib.rs:108`, `src/admin/routing.rs:51`, `src/admin/providers.rs`, `src/security/mod.rs`, `src/upstream/mod.rs:53`, `AGENTS.md`
- **Authentication** uses hashed gateway keys for proxy clients, encrypted provider credentials for outbound calls, and hashed session identifiers for admin access. The protected admin router adds CSRF and mutation limits and serves no-store responses. `src/proxy/forward.rs:82`, `src/admin/providers.rs`, `src/admin/mod.rs:268`, `src/admin/mod.rs:336`, `src/crypto.rs`

---

*Architecture analysis: 2026-12-10*
