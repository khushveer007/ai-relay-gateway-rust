# AI Relay Gateway (Rust) — System Architecture

## 1. Reference Repository Analysis & Architectural Critique

The reference implementation (`https://github.com/khushveer007/ai-relay-gateway`) is a Cloudflare Workers + D1 TypeScript gateway supporting multi-provider, multi-key API relaying for Claude Code, OpenAI Codex CLI, and OpenAI/Anthropic SDKs.

### Limitations & Problems Identified in the Reference Implementation

| Area | Reference Limitation | Rust Self-Hosted Solution |
| --- | --- | --- |
| **Runtime & Vendor Lock-in** | Tightly coupled to Cloudflare Workers, D1, Workers Static Assets, and Cron Triggers. Subject to 10 ms free-tier CPU limits and 50-subrequest caps. | Single self-contained Linux binary (AMD64/ARM64) using Tokio + Axum + SQLite WAL + embedded frontend assets (`rust-embed`). Zero cloud lock-in, no Node.js in production. |
| **State Consistency & Race Conditions** | 30-second stale per-isolate config cache; concurrent requests across isolates can double-select keys, miss disabled keys for 30 s, or race on key-state patches. | Single-process lock-free `ArcSwap<ConfigSnapshot>` swapped atomically on every mutation, paired with `DashMap<i64, Arc<KeyRuntime>>` for atomic per-key concurrency permits and instant health updates without holding DB locks across I/O. |
| **Authentication & Brute-Force Security** | Plaintext `ADMIN_PASSWORD` env comparison; per-isolate in-memory brute-force map bypassable across isolates; no session revocation; no CSRF token beyond `Content-Type: application/json`; no admin mutation rate limiting. | Argon2id password hashing, DB-backed revocable session tokens (SHA-256 hashed), `HttpOnly; SameSite=Strict; Secure` cookies, session-bound `X-CSRF-Token`, bounded TTL-evicting login & admin mutation rate limiters, plus audit logging. |
| **SSRF & Body Size Safety** | Accepts arbitrary `base_url` / `balance_path` without blocking private/loopback/metadata IPs; `req.arrayBuffer()` has no explicit request size cap; no DNS rebinding protection. | Strict URL validator + custom DNS-validating `reqwest` resolver that blocks loopback, RFC1918, link-local, and cloud metadata IPs unless explicitly opted in (`ALLOW_PRIVATE_UPSTREAMS=true`). Configurable max body limits for proxy and admin routes. |
| **ReDoS Vulnerability** | Admin-supplied `body_regex` compiled as JS `RegExp`, vulnerable to catastrophic backtracking. | Rust `regex` crate uses a linear-time finite automaton (immune to ReDoS) with explicit compiled size limits. |
| **Model Extraction Fragility** | Regex scanning on JSON body can false-positive on escaped quotes inside string values (`\"model\":\"...\"`). | Fast structural JSON scanner / top-level field extractor for accurate `model` extraction and surgical byte-span rewriting without mutating unknown fields or blowing memory. |
| **Failover & Retry Storm Resilience** | No circuit breakers, no retry budgets, no exponential backoff with jitter, no overall request deadline, no per-key concurrency limits, no weighted key selection. | Full provider circuit breakers (Closed / Open / Half-Open), token-bucket retry budget, exponential backoff with jitter, `Retry-After` honoring, overall request deadlines, RAII per-key concurrency guards, and weighted key selection. |
| **SSE Streaming Reliability** | Peek buffer has no timeout; stream reader has no idle timeout; potential log loss on abrupt disconnect; no reverse-proxy anti-buffering header (`X-Accel-Buffering: no`). | Native async streaming with incremental UTF-8 decoder, bounded peek timeout & byte cap, configurable stream idle timeout, immediate upstream cancellation on client drop, `X-Accel-Buffering: no`, and request accounting at stream completion. |
| **Background Maintenance** | Sequential synchronous cron balance checks (risk of 30 s timeout); no periodic model cache refresh; no health probes. | Supervised, `CancellationToken`-cancellable Tokio background services with bounded concurrency semaphores for cooldowns, exhausted key recovery, balance refresh, model discovery, health checks, daily cost rollup, log retention, and WAL checkpoints. |
| **Operational Visibility & Recovery** | No audit logs, no real-time live log streaming, no backup/restore endpoints, no encryption key rotation CLI, no legacy import tool. | Full `audit_logs`, real-time SSE admin event stream (`/api/admin/events`), online SQLite backup/restore + JSON export/import, `rotate-encryption-key` CLI, and `import-legacy` D1 migration tool. |

---

## 2. Feature Parity Checklist

Every feature from the reference repository is preserved and extended:

- [x] **Proxy Endpoints**: `POST /v1/chat/completions`, `POST /v1/responses`, `POST /v1/messages`, `POST /v1/messages/count_tokens`, `POST /v1/images/generations`, `POST /v1/images/edits`, `GET /v1/models`, plus transparent `/v1/*` passthrough.
- [x] **Client Compatibility**: Claude Code (`ANTHROPIC_BASE_URL` / `ANTHROPIC_AUTH_TOKEN`), OpenAI Codex CLI (`wire_api = "responses"`), OpenAI SDK, Anthropic SDK, OpenCode.
- [x] **Payload Fidelity**: Preserves all unknown request/response fields, tool calls, reasoning parameters, multimodal inputs, multipart image uploads, and provider-specific headers. Optional explicit protocol translation when configured.
- [x] **Provider Management**: Multiple formats (`anthropic`, `openai-chat`, `openai-responses`, `openai-image-generation`, `openai-image-edit`), custom `base_url`, custom `extra_headers`, `timeout_ms`, `stream_idle_timeout_ms`, `max_concurrency`, `model_map` (exact + glob), `model_allowlist`, model discovery & caching, `balance_mode` (`standard`/`custom`/`none`), `recheck_mode` (`auto`/`balance`/`manual`), `test_model`, `parse_usage`, `drop_codes`/`drop_message`, enable/disable, test connection.
- [x] **API Key Management**: Multiple encrypted keys per provider (AES-256-GCM), `sequential`, `round_robin`, and `weighted` selection, priority ordering, per-key `weight` and `max_concurrency`, cooldowns, exhaustion detection, invalid key protection (`status NOT IN ('invalid','disabled')` unless force-enabled), balance checking, 1-token test key, exhausted key recheck.
- [x] **Routing & Failover**: Precedence 1) Gateway key route binding -> 2) First matching model glob route (by position) -> 3) Default route. Ordered provider failover chain, retry budgets, RAII-guarded circuit breakers (`CircuitPermit`), exponential backoff with jitter (skipped on terminal failure), request deadlines.
- [x] **Error Classification Engine**: `EXHAUSTED`, `INVALID_KEY`, `RATE_LIMITED`, `UPSTREAM_ERROR`, `CLIENT_ERROR`. Status code specs (`402`, `401,403`, `500-599`), linear-time regex matching, provider-specific (including `drop_list` at priority `-1`) before global rules, embedded 2xx JSON/SSE error detection, `Retry-After` parsing, dashboard rule tester.
- [x] **SSE Streaming**: First-event peek before committing response headers, zero silent mid-stream failover, minimal buffering, backpressure, idle timeout, upstream cancellation on client disconnect, incremental token usage extraction.
- [x] **Pricing & Cost Capture**: Exact integer pico/nano-USD model pricing catalog, overrides, aliases, long-context tier thresholds, cache read savings, daily cost rollup, rollup-guarded log cleanup.
- [x] **Admin Dashboard & Real-Time UI**: Light/dark themes, Overview, Providers, API Keys, Gateway Keys, Routes, Models & Pricing, Error Rules (+ tester), Live Request Logs (SSE), Usage Analytics, Provider Health, System Settings (+ audit logs), Backup & Restoration.
- [x] **Operations & Deployment**: `/healthz`, `/readyz`, Docker multi-arch (`amd64`/`arm64`), Docker Compose, `systemd` unit, Caddyfile (automatic HTTPS), interactive `install.sh`, upgrade/backup/restore scripts, GitHub Actions CI + release workflow, benchmarks.

---

## 3. High-Level System Architecture

```text
                           ┌──────────────────────────────────────────┐
                           │        Caddy / Reverse Proxy (TLS)       │
                           │    flush_interval -1 (SSE unbuffered)    │
                           └────────────────────┬─────────────────────┘
                                                │ HTTP/1.1 or H2
                           ┌────────────────────▼─────────────────────┐
                           │      Axum HTTP Server & Middleware       │
                           │  Request-ID · Tracing · Body Limits ·    │
                           │  CORS · Rate Limits · Graceful Shutdown  │
                           └───┬────────────────┬─────────────────┬───┘
                               │                │                 │
               ┌───────────────▼──┐    ┌────────▼────────┐   ┌────▼──────────────┐
               │   Proxy /v1/*    │    │ Admin /api/admin│   │ Embedded SPA UI   │
               │ Auth (SHA-256)   │    │ Session + CSRF  │   │ rust-embed static │
               │ Format Detect    │    │ CRUD + SSE Live │   │ React/TW/shadcn   │
               │ Route Resolve    │    │ Backup/Restore  │   │                   │
               └────────┬─────────┘    └────────┬────────┘   └───────────────────┘
                        │                       │
      ┌─────────────────▼───────────────────────▼──────────────────┐
      │              Shared In-Memory Runtime State                │
      │  • ArcSwap<ConfigSnapshot>  (lock-free config reads)       │
      │  • DashMap<KeyId, KeyRuntime> (permits, health, RR/weight) │
      │  • DashMap<ProviderId, CircuitBreaker> (Closed/Open/Half)  │
      │  • RetryBudget (token-bucket storm protection)             │
      │  • Broadcast<LiveEvent> (live dashboard SSE)               │
      │  • Bounded mpsc<LogEntry> (async batched log writer)       │
      └────────┬────────────────────────────────┬──────────────────┘
               │                                │
    ┌──────────▼──────────────┐      ┌──────────▼──────────────────┐
    │ Reqwest (Rustls) Pool   │      │ SQLx SQLite Pool (WAL Mode) │
    │ • Custom SSRF-safe DNS  │      │ • Migrations (embedded)     │
    │ • HTTP keep-alive / H2  │      │ • Providers, Keys (AES-GCM) │
    │ • SSE Peek & Stream Tap │      │ • Routes, Rules, Prices     │
    │ • Cancel-on-drop        │      │ • Request Logs, Rollups     │
    └─────────────────────────┘      │ • Sessions, Audit Logs      │
                                     └──────────▲──────────────────┘
                                                │
                         ┌──────────────────────┴──────────────────┐
                         │   Supervised Tokio Background Tasks     │
                         │  • Batched Log Flusher                  │
                         │  • Cooldown & Exhausted Key Recovery    │
                         │  • Balance & Model Cache Refresh        │
                         │  • Provider Health Monitor              │
                         │  • Cost Rollup, Retention & WAL Maint.  │
                         └─────────────────────────────────────────┘
```

### Core Invariants

1. **Zero Locks Held Across Network I/O**: Config snapshots are cloned via `ArcSwap::load()` (atomic pointer load). Per-key concurrency is tracked with lock-free `AtomicU32` via an RAII `KeyPermit` guard. Database updates happen asynchronously or outside upstream HTTP awaits.
2. **No Mid-Stream Failover**: Once `peek_sse_stream` classifies the first meaningful SSE event as content and Axum commits the response stream to the client, the gateway never retries or switches providers.
3. **Protected Key States**: Keys marked `invalid` or `disabled` are never reactivated automatically by proxy traffic, balance checks, or background rechecks; only an explicit admin `force` re-enable restores them.
4. **Fail-Closed Security**: Upstream URLs are validated at config time and DNS resolution time against SSRF rules. Public network binds require explicit opt-in (`ALLOW_PUBLIC_BIND=true`) and configured secrets. Credentials are never logged.

---

## 4. Database Schema Design (SQLite WAL)

Configured on every connection:
- `PRAGMA journal_mode = WAL;`
- `PRAGMA foreign_keys = ON;`
- `PRAGMA synchronous = NORMAL;`
- `PRAGMA busy_timeout = 5000;`
- `PRAGMA temp_store = MEMORY;`

### Tables

1. **`providers`**:
   - Core fields from reference (`id`, `name`, `base_url`, `formats`, `key_strategy`, `model_map`, `models`, `models_fetched_at`, `model_allowlist`, `balance_mode`, `balance_path`, `balance_field`, `balance_divisor`, `recheck_mode`, `recheck_hours`, `test_model`, `parse_usage`, `timeout_ms`, `extra_headers`, `enabled`, `created_at`)
   - Extended fields: `provider_type` (`relay`, `openai`, `anthropic`, `openai-responses`, `custom`), `protocol_mode` (`passthrough` | `translate`), `stream_idle_timeout_ms`, `max_concurrency`, `cb_failure_threshold`, `cb_cooldown_s`, `health_status`, `last_health_check_at`, `last_health_error`.
2. **`provider_keys`**:
   - Reference fields (`id`, `provider_id`, `alias`, `key_enc`, `key_hint`, `priority`, `status`, `status_reason`, `status_code`, `status_changed_at`, `cooldown_until`, `next_recheck_at`, `balance`, `balance_checked_at`, `created_at`)
   - Extended fields: `weight` (default 1), `max_concurrency` (nullable, inherits provider default), `key_version` (encryption key version, default 1).
3. **`routes`** & **`route_providers`**:
   - Ordered named routes (`id`, `name`, `model_patterns`, `is_default`, `position`, `created_at`) and ordered provider links (`route_id`, `provider_id`, `position`).
4. **`error_rules`**:
   - Global (`provider_id IS NULL`) and per-provider rules (`id`, `provider_id`, `priority`, `status_codes`, `body_regex`, `action`, `cooldown_s`, `note`, `enabled`, `origin`). Seeded with the complete default global rule set (OpenAI, Anthropic, `new-api`/`one-api` English & Chinese patterns).
5. **`gateway_keys`**:
   - Reference fields (`id`, `name`, `key_hash`, `key_prefix`, `route_id`, `enabled`, `created_at`)
   - Limits include `rpm_limit`, `max_concurrency`, and `spend_limit_nano_usd`. A null limit means unlimited. The key also stores `last_used_at`, `spend_total_nano_usd`, and `disabled_reason` (`manual`, `spend_limit`, or `unknown_cost`).
   - The admin API accepts `spend_limit_usd` as a decimal string with up to nine fractional digits. Omit it to keep the cap or send null to clear it. The API and JSON backups return nanodollars as decimal strings to preserve precision.
   - After a completed 2xx upstream response, request logging and spend accounting share one SQLite transaction. The gateway publishes the result before completing the response. Local rejections and failed non-2xx attempts use the batched log writer. For capped keys, a completed 2xx response with unresolvable cost (or a persistence failure) blocks new requests while the gateway persists the `unknown_cost` lock.
6. **`request_logs`**:
   - Reference fields (`id`, `ts`, `gateway_key_id`, `route_id`, `format`, `path`, `model`, `upstream_model`, `provider_id`, `key_id`, `status`, `stream`, `latency_ms`, `ttfb_ms`, `input_tokens`, `output_tokens`, `cache_tokens`, `failovers`, `attempts`, `error`, plus all cost capture columns `cache_write_tokens`, `cost_nano_usd`, `cost_reason`, `priced_model`, `price_match_type`, `price_tier_threshold_tokens`, `cache_read_savings_nano_usd`)
   - Extended fields: `gateway_overhead_ms`, `upstream_ttfb_ms`, `client_ip_hash`, `request_id`.
7. **`model_prices`**, **`model_price_aliases`**, **`daily_cost_rollup`**, **`cost_rollup_progress`**:
   - Preserved with identical semantics, capacity triggers, and rollup-before-delete trigger.
8. **`settings`**:
   - Key-value configuration (`log_retention_days`, `max_attempts`, `balance_refresh_hours`, `config_version`, `cost_capture_since_ms`, `request_timeout_ms`, `stream_idle_timeout_ms`, `retry_budget_percent`, `retry_base_backoff_ms`, `health_check_interval_s`, `model_refresh_hours`, `admin_rpm_limit`).
9. **`admin_sessions`**:
   - Server-side revocable admin sessions (`token_hash` PK, `csrf_token`, `created_at`, `expires_at`, `last_seen_at`, `ip_address`, `user_agent`).
10. **`audit_logs`**:
    - Immutable audit trail (`id`, `ts`, `actor`, `ip_address`, `action`, `target_type`, `target_id`, `summary`, `status`).

---

## 5. API Compatibility Specification

### Proxy Endpoints (`/v1/*`)

| Endpoint | Wire Format | Auth | Behavior |
| --- | --- | --- | --- |
| `POST /v1/chat/completions` | `openai-chat` | `Authorization: Bearer` / `x-api-key` / `api-key` | Streaming SSE & non-streaming JSON; preserves all unknown fields, tools, reasoning, multimodal payloads. |
| `POST /v1/responses` | `openai-responses` | Same | Full OpenAI Responses API & Codex CLI support. |
| `POST /v1/messages` | `anthropic` | Same | Full Anthropic Messages API & Claude Code support; injects `anthropic-version: 2023-06-01` if absent. |
| `POST /v1/messages/count_tokens` | `anthropic` | Same | Transparently routed to Anthropic-capable providers on matching route. |
| `POST /v1/images/generations` | `openai-image-generation` | Same | Non-streaming JSON passthrough with model mapping and fast-path error check for `b64_json` / URL image responses. |
| `POST /v1/images/edits` | `openai-image-edit` | Same | `multipart/form-data` & JSON passthrough; surgically rewrites the `model` field while preserving binary image parts untouched. |
| `GET /v1/models` | Merged list | Same | Returns merged OpenAI + Anthropic compatible model list (`id`, `object`, `type`, `display_name`, `created`, `created_at`, `owned_by`, `has_more`, `first_id`, `last_id`) scoped to the gateway key's reachable routes. |
| `ANY /v1/*` | Path-detected | Same | Transparent passthrough for additional compatible endpoints (e.g., `/v1/embeddings`, `/v1/completions`). |

### Protocol Translation (Opt-In Only)

By default, every provider runs in `protocol_mode = "passthrough"`, preserving every client field untouched. Only when a provider is explicitly configured with `protocol_mode = "translate"` and supports an alternate wire format will the gateway translate between `openai-chat` and `anthropic` formats (documented clearly in provider configuration).

### Operational & Admin Endpoints

- `GET /healthz`: Liveness probe (`200 OK`, `{ "ok": true, "version": "...", "uptime_s": ... }`).
- `GET /readyz`: Readiness probe (checks SQLite connectivity + loaded config snapshot; `200 OK` or `503 Service Unavailable`).
- `GET /api/health`: Legacy compatibility alias for `/healthz`.
- `POST /api/admin/login`, `POST /api/admin/logout`, `GET /api/admin/session` (returns `{ ok, csrf_token }`).
- `GET /api/admin/events`: Authenticated SSE stream pushing real-time request logs, key state transitions, and circuit breaker changes.
- Full CRUD & action routes under `/api/admin/`:
  - `/providers`, `/providers/test-connection`, `/providers/:id`, `/providers/:id/fetch-models`, `/providers/:id/keys`, `/providers/:id/keys/reorder`, `/providers/:id/check-balances`, `/providers/:id/health-check`, `/providers/:id/circuit/reset`
  - `/keys`, `/keys/:id`, `/keys/:id/check-balance`, `/keys/:id/test`, `/keys/:id/recheck`
  - `/routes`, `/routes/:id`
  - `/rules`, `/rules/:id`, `/rules/test`
  - `/gateway-keys`, `/gateway-keys/:id`
  - `/prices`, `/prices/models`, `/prices/import`, `/prices/override`, `/prices/alias`
  - `/settings`, `/logs`, `/stats`, `/health`, `/audit-logs`
  - `/backup/sqlite`, `/backup/config`, `/restore/config`, `/maintenance/run`
