<div align="center">

<img src="assets/logo.svg" alt="AI Relay Gateway Logo" width="116" height="116" />

# AI Relay Gateway (Rust)

**A high-performance, self-hosted, single-binary AI Relay Gateway for Linux VPS & Cloud Servers**

[![CI](https://github.com/khushveer007/ai-relay-gateway-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/khushveer007/ai-relay-gateway-rust/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/khushveer007/ai-relay-gateway-rust?label=Release&logo=github)](https://github.com/khushveer007/ai-relay-gateway-rust/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-1.89%2B-orange?logo=rust)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Linux-amd64%20%7C%20arm64-blue?logo=linux)](#-deployment--operations)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Multi-provider failover · Automatic API key rotation · First-event SSE stream peeking · Exact cost capture · Embedded HeroUI v3 admin console

*Built from first principles in Rust (Axum + Tokio + Reqwest/Rustls + SQLx SQLite WAL) — completely independent of Cloudflare Workers, D1, KV, Redis, or Node.js at runtime.*

[Quick Start](#-quick-start) · [Admin Console](#admin-console) · [Connecting Clients](#-connecting-clients) · [Architecture](#-architecture) · [Benchmarks](#-benchmarks) · [CLI & Migration](#-cli-utilities--cloudflare-d1-migration) · [Deployment](#-deployment--operations)

</div>

---

## Why Rebuild in Rust?

Originally inspired by [`ai-relay-gateway`](https://github.com/khushveer007/ai-relay-gateway) (Cloudflare Workers + D1), this complete ground-up Rust rewrite is engineered for continuous self-hosted operation on any Linux VPS—including **Oracle Cloud ARM64** free-tier instances, Hetzner, DigitalOcean, or home servers:

- **Single ~13 MiB Executable**: Bundles the HTTP proxy, SQLite WAL engine, background maintenance workers, and the compiled React + Tailwind CSS admin dashboard (`rust-embed`). **No Node.js, Redis, or external database required.**
- **Zero Lock-Contention Hot Path**: Uses lock-free `ArcSwap<ConfigSnapshot>` snapshots and atomic RAII `KeyPermit` concurrency guards—never holding database locks or mutexes across upstream network I/O.
- **Bulletproof SSE Streaming**: Peeks the first meaningful SSE event *before* committing HTTP 200 headers so relays that embed errors inside `200 text/event-stream` responses transparently fail over—while strictly preventing silent mid-stream provider switches once content has been delivered.
- **Security by Default**: AES-256-GCM credential encryption at rest, Argon2id admin password hashing, revocable server-side sessions + CSRF tokens, ReDoS-immune linear-time regex classification, SSRF URL + connect-time DNS IP validation, and audit logging.

---

## ✨ Features

| Category | Capabilities |
| --- | --- |
| **API Compatibility** | Transparent passthrough for `POST /v1/chat/completions`, `POST /v1/responses`, `POST /v1/messages`, `POST /v1/messages/count_tokens`, `POST /v1/images/generations`, `POST /v1/images/edits` (JSON + `multipart/form-data`), and merged `GET /v1/models`. Preserves all unknown request/response fields, tool calling, reasoning parameters, multimodal inputs, and binary image uploads. Optional opt-in `openai-chat ↔ anthropic` translation. |
| **Provider Management** | OpenAI-compatible, Anthropic-compatible, OpenAI Responses, and third-party relays (`new-api`, `one-api`, etc.). Custom base URLs, custom HTTP headers, configurable timeouts & stream idle timeouts, exact & wildcard glob model mappings (`claude-3-7-sonnet-*`), strict allowlists, and cached model discovery. |
| **Intelligent Key Pool** | Multiple encrypted API keys per provider with `sequential`, `round_robin`, and `weighted` selection, per-key concurrency limits, quota exhaustion detection, invalid-key protection (`drop_list`), balance monitoring (`standard` & custom JSON paths), and automatic recovery checks. |
| **Routing & Failover** | Strict 3-tier precedence: **1) Gateway key route binding → 2) Model glob pattern → 3) Default route**. Ordered provider chains, multi-round transient error retries up to `max_attempts`, optional per-provider **circuit breakers** (`cb_failure_threshold`, disabled by default at `0`), optional token-bucket **retry budgets** (`retry_budget_percent`, disabled by default at `0`), exponential backoff with jitter, `Retry-After` honoring, and overall request deadlines. |
| **Error Classification** | Built-in rules for OpenAI, Anthropic, and `new-api`/`one-api` (English & Chinese error messages) plus custom per-provider/global status & linear-time regex rules, embedded 2xx JSON/SSE detection, and an interactive dashboard **Rule Tester**. |
| **Advanced SSE Engine** | Incremental UTF-8 chunk decoding, proper `\n\n` & `\r\n\r\n` boundary parsing, bounded channel backpressure, configurable idle timeouts, immediate upstream cancellation on client disconnect, `X-Accel-Buffering: no`, and streaming token usage & nanodollar cost capture. |
| **Embedded Admin Console** | Responsive HeroUI v3 console with 12 authenticated views, light and dark themes, and real-time SSE updates. |
| **Background Services** | Supervised, `CancellationToken`-cancellable Tokio tasks for batched async request log flushing, cooldown recovery, exhausted key rechecks, balance & model cache refresh, provider health probes, daily cost rollups, log retention cleanup, and SQLite WAL maintenance. |

---

## Admin Console

Open the gateway URL to sign in. The Rust binary serves the console, admin API, and authenticated event stream on the same origin. The console follows your system theme on first use and remembers your selection. Existing bookmarked routes such as `/#/providers` still work.

| Navigation | Views |
| --- | --- |
| **Monitoring** | Overview, Analytics & Cost, Live Logs, and Provider Health |
| **Relay configuration** | Providers, API Keys, Gateway Keys, Routes, Models & Pricing, and Error Rules |
| **Administration** | Settings and Backup & Restore |

On phones, the bottom navigation gives quick access to Overview, Analytics, Providers, and Logs. **More** opens all views. You can reorder failover providers by keyboard and open data tables to read chart values.

---

## 🏗 Architecture

```mermaid
flowchart LR
    Clients["Clients<br/>Claude Code · Codex CLI<br/>OpenAI / Anthropic SDKs"] --> Proxy["Caddy / Reverse Proxy<br/>Auto HTTPS · flush_interval -1"]
    Proxy --> Axum["Axum + Tokio Server<br/>Auth · Rate Limits · CORS · Body Caps"]
    Axum --> V1["/v1/* Proxy Engine<br/>Route Resolve · KeyPermit · Circuit Breaker<br/>SSE First-Event Peek · UsageTap"]
    Axum --> Admin["/api/admin/* + SSE Events<br/>Argon2id · Sessions · CSRF · Audit Log"]
    Axum --> UI["Embedded React Dashboard<br/>rust-embed SPA"]
    V1 --> Upstream["Reqwest (Rustls) Pool<br/>SSRF SafeDnsResolver · Keep-Alive"]
    Upstream --> Providers["Upstream Providers & Relays<br/>OpenAI · Anthropic · new-api · Custom"]
    V1 --> Runtime["In-Memory Runtime<br/>ArcSwap Snapshot · DashMap · RetryBudget"]
    Admin --> SQLite["SQLite (WAL Mode)<br/>AES-256-GCM Keys · Logs · Rollups"]
    Runtime --> Workers["Supervised Background Workers<br/>Batched Logs · Recovery · Probes · Retention"]
    Workers --> SQLite
```

For full architectural details, schema documentation, and design trade-offs, see [ARCHITECTURE.md](ARCHITECTURE.md).

---

## 📊 Benchmarks

Measured with Criterion on release builds (`cargo bench --bench gateway_bench`):

| Benchmark | Median Time | Description |
| --- | ---: | --- |
| `routing/resolve_route` | **294 ns** | 3-tier route resolution with model glob matching |
| `keys/select_round_robin_10` | **2.04 µs** | Lock-free health check & round-robin ordering across 10 keys |
| `sse/peek_and_usage_tap` | **2.64 µs** | First-event SSE peek + Anthropic streaming token extraction |
| `classifier/classify_429_and_body` | **5.38 µs** | ReDoS-safe regex + status rule chain + `Retry-After` parsing |
| `payload/extract_and_rewrite_model_128kb` | **87.6 µs** | Structural top-level JSON scan & surgical byte-span rewrite on 128 KiB payload |

---

## 🚀 Quick Start

### Option 1: One-Command Ubuntu Server Deploy (Easiest — No Domain Needed!)

Run this single command on a fresh Ubuntu 22.04/24.04 VPS (AMD64 or Oracle Cloud ARM64). It installs Docker if needed, builds the gateway, sets up secrets, configures free automatic HTTPS via `sslip.io` (or your own domain, or direct IP), and starts everything:

```bash
curl -fsSL https://raw.githubusercontent.com/khushveer007/ai-relay-gateway-rust/main/scripts/deploy-ubuntu.sh | sudo bash
```

### Option 2: Native Binary + `systemd` Installer (No Docker)

For a source install or upgrade, make sure Rust, Bun 1.5.0 and Node.js 22.12+ are on the root user's PATH. The installer can also use a prebuilt executable at `target/release/ai-relay-gateway`.

Installs the native binary, generates `ENCRYPTION_KEY` and an Argon2id `ADMIN_PASSWORD_HASH`, locks down secrets (`0640 root:gateway`), applies SQLite migrations, installs a hardened `systemd` unit, optionally configures Caddy HTTPS, and verifies `/readyz`:

```bash
git clone https://github.com/khushveer007/ai-relay-gateway-rust.git
cd ai-relay-gateway-rust
sudo ./scripts/install.sh
```

### Option 3: Manual Docker Compose (with Optional Automatic HTTPS)

```bash
git clone https://github.com/khushveer007/ai-relay-gateway-rust.git
cd ai-relay-gateway-rust
cp .env.example .env

# Generate required secrets and paste into .env:
openssl rand -base64 32
docker compose run --rm gateway hash-password

# Run locally on 127.0.0.1:8080 behind your own reverse proxy:
docker compose up -d

# Or run with bundled Caddy automatic HTTPS (set GATEWAY_DOMAIN in .env):
docker compose --profile https up -d
```

### Option 4: Build & Run from Source

Use Bun 1.5.0 for frozen installs and Node.js 22.12+ for the dashboard tools. The gateway runs without either tool after compilation.

```bash
# 1. Build embedded React dashboard
cd web && bun ci && bun run typecheck && bun run build && cd ..

# 2. Build optimized single binary
cargo build --release --bin ai-relay-gateway

# 3. Configure secrets
export ENCRYPTION_KEY="$(openssl rand -base64 32)"
export ADMIN_PASSWORD_HASH="$(./target/release/ai-relay-gateway hash-password --password 'your-strong-password')"

# 4. Launch server (binds 127.0.0.1:8080 by default)
./target/release/ai-relay-gateway serve
```

Open `http://127.0.0.1:8080` to sign into the admin dashboard.

---

## 🔌 Connecting Clients

1. Open the dashboard → **Providers** to add one or more upstream providers and API keys.
2. Open **Gateway Keys** and create a client key (`sk-gw-…`).

### Lifetime spend caps

In **Gateway Keys**, set **Lifetime Spend Cap (USD)** when creating or editing a key. Leave it blank for unlimited spend. A cap of `0` blocks use immediately. The dashboard shows estimated spend, the cap, the remaining amount, and why a key is disabled.

The estimate uses reported usage and model prices. Previously recorded charges count, including charges from before the cap was set. A request that reaches the cap finishes normally. Requests already in progress can also finish, so the total can exceed the cap.

- **Cap reached** returns HTTP 403 with `spending_limit_reached`. Raise the cap above the total or clear it to restore access. To change the cap while keeping the key off, select **Keep manually disabled** before saving.
- **Unknown spend** returns HTTP 403 with `spend_unknown` on capped keys when a completed upstream response has no resolvable cost (for example, an unpriced model, omitted usage, or a stream disconnected before final usage). Check usage reporting and model prices, then explicitly enable the key or clear its cap. Failed failover attempts, non-2xx errors, and uncapped keys do not trigger an unknown-spend lock.

Upgrading counts historical charges with known prices and preserves existing key status. Restoring a JSON backup for the same key keeps the higher lifetime total and preserves any manual or active unknown-spend lock.

### Claude Code

```bash
export ANTHROPIC_BASE_URL="https://gateway.example.com"
export ANTHROPIC_AUTH_TOKEN="sk-gw-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
```

Or in `~/.claude/settings.json`:

```json
{
  "env": {
    "ANTHROPIC_BASE_URL": "https://gateway.example.com",
    "ANTHROPIC_AUTH_TOKEN": "sk-gw-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
  }
}
```

### OpenAI Codex CLI

Add to `~/.codex/config.toml`:

```toml
model_provider = "gateway"

[model_providers.gateway]
name = "AI Relay Gateway"
base_url = "https://gateway.example.com/v1"
env_key = "GATEWAY_KEY"
wire_api = "responses"
```

```bash
export GATEWAY_KEY="sk-gw-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
```

### OpenAI SDK / Anthropic SDK / OpenCode

```bash
# OpenAI SDK / OpenCode
export OPENAI_BASE_URL="https://gateway.example.com/v1"
export OPENAI_API_KEY="sk-gw-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"

# Anthropic SDK
export ANTHROPIC_BASE_URL="https://gateway.example.com"
export ANTHROPIC_API_KEY="sk-gw-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
```

---

## 🚦 Error Classification & Failover Rules

Every failed upstream request—and every HTTP `200` JSON or SSE stream containing an embedded error—is evaluated against provider-specific rules first (including provider drop-lists at priority `-1`), then global rules ordered by `priority`:

| Action | Key State Effect | Routing Behavior |
| --- | --- | --- |
| `EXHAUSTED` | Marks key `exhausted` and schedules automatic recheck | Immediately rotates to the **next healthy key** (or next provider) |
| `INVALID_KEY` | Permanently marks key `invalid` (protected from auto-reactivation) | Immediately rotates to the **next healthy key** (or next provider) |
| `RATE_LIMITED` | Leaves key `active` (no key cooldown) | Immediately rotates to the **next healthy key** (or next provider), then retries short-lived `429` responses across rounds up to `max_attempts` |
| `UPSTREAM_ERROR` | Key is **not** penalized; records provider failure telemetry (optional circuit breaker off by default) | Tries the **next provider** in the route first, then retries transient upstream failures across rounds with jittered backoff up to `max_attempts` |
| `CLIENT_ERROR` | Key is **not** penalized | Returns the upstream `4xx` response directly to client (**never retried** on the rejecting provider; provider-specific payload/media/turn-limit `4xx` responses and non-origin fallback `4xx` responses while a preferred Responses origin is still retryable can fail over to another provider before returning `4xx`) |

Each active provider key has its own concurrency limit. Two keys limited to one request each allow two simultaneous requests through the relay. The provider may still share capacity across keys. If all eligible slots are busy before the first attempt, the relay waits 150 ms and checks once more within the request deadline. If they remain busy, it returns HTTP `429` with zero upstream attempts.

The default rules classify HTTP `429` concurrency reserve exhaustion as `RATE_LIMITED` before checking for depleted credit. This keeps the key active and allows failover. For HTTP `429` responses with the message “Too many pending requests”, the relay tries the same key up to twice more before sending any response to the client, subject to the request deadline and retry budget. It uses a short backoff and returns longer upstream `Retry-After` hints to the client. When **Keep retrying pending requests** (`keep_retrying_pending_requests`) is enabled under **Settings → Retries**, the relay keeps retrying that key with bounded backoff until the overall request deadline instead of stopping after two retries.

---

## 🛠 CLI Utilities & Cloudflare D1 Migration

```bash
# Generate an Argon2id hash for ADMIN_PASSWORD_HASH
ai-relay-gateway hash-password

# Apply SQLite migrations explicitly
ai-relay-gateway migrate --database ./data/gateway.db

# Rotate ENCRYPTION_KEY atomically across all stored provider keys
ai-relay-gateway rotate-encryption-key \
  --database ./data/gateway.db \
  --old-key "$OLD_KEY" \
  --new-key "$NEW_KEY"

# Create consistent online SQLite backup (VACUUM INTO) or portable JSON export
ai-relay-gateway backup --database ./data/gateway.db --output ./backup.sqlite
ai-relay-gateway backup --database ./data/gateway.db --output ./config.json --json

# Restore from a JSON configuration bundle
ai-relay-gateway restore --database ./data/gateway.db --input ./config.json

# Migrate from the original Cloudflare D1 ai-relay-gateway SQLite export
ai-relay-gateway import-legacy \
  --database ./data/gateway.db \
  --legacy-db ./legacy-d1.sqlite \
  --legacy-encryption-key "$OLD_CF_ENCRYPTION_KEY" \
  --encryption-key "$NEW_ENCRYPTION_KEY"
```

---

## ⚙️ Environment Variables

See [`.env.example`](.env.example) for a complete template.

| Variable | Default | Description |
| --- | --- | --- |
| `ENCRYPTION_KEY` | *(required)* | 16+ char secret (32 random bytes base64 recommended) for AES-256-GCM key encryption |
| `ADMIN_PASSWORD_HASH` | *(required)* | Argon2id PHC hash generated via `ai-relay-gateway hash-password` |
| `GATEWAY_HOST` | `127.0.0.1` | Bind IP address |
| `GATEWAY_PORT` | `8080` | Bind TCP port |
| `ALLOW_PUBLIC_BIND` | `false` | Must be `true` to bind to `0.0.0.0` or any non-loopback address |
| `DATABASE_PATH` | `./data/gateway.db` | Path to persistent SQLite WAL database |
| `DB_MAX_CONNECTIONS` | `16` | Bounded SQLx SQLite pool size |
| `COOKIE_SECURE` | `true` (non-loopback) | Enforce `Secure` attribute on admin session cookie |
| `ALLOW_PRIVATE_UPSTREAMS` | `false` | Keep `false` in production; set `true` only for local Ollama/vLLM/LAN relays |
| `MAX_PROXY_BODY_BYTES` | `67108864` (64 MiB) | Maximum proxy request body size |
| `CORS_ALLOWED_ORIGINS` | *(empty)* | Optional comma-separated origin allowlist |
| `LOG_FORMAT` | `pretty` | Structured log output: `pretty` or `json` |

If an existing deployment sets `MAX_PROXY_BODY_BYTES=16777216`, update that setting to `67108864` or remove it to use the new default. Restart the gateway to apply the change.

---

## 📦 Deployment & Operations

- **Health Endpoints**: `GET /healthz` (liveness) and `GET /readyz` (readiness verifying SQLite & loaded config).
- **Reverse Proxy**: [`deploy/Caddyfile`](deploy/Caddyfile) enables automatic Let's Encrypt HTTPS and sets `flush_interval -1` so SSE streams are never buffered.
- **Per-Provider Cloudflare Worker Proxy**: [`docs/cloudflare-worker-proxy.md`](docs/cloudflare-worker-proxy.md) + [`deploy/cloudflare-worker-proxy.js`](deploy/cloudflare-worker-proxy.js) document routing an individual upstream provider through Cloudflare's edge when a VPS IP range is blocked or rate-limited.
- **Systemd Service**: [`deploy/ai-relay-gateway.service`](deploy/ai-relay-gateway.service) runs unprivileged with strict filesystem sandboxing (`ProtectSystem=strict`, `NoNewPrivileges=true`).
- **Maintenance Scripts**:
  - `./scripts/install.sh` — Interactive VPS setup
  - `./scripts/upgrade.sh` — Automated backup → build → atomic binary swap → migrate → restart → `/readyz` verify
  - `./scripts/backup.sh` — Timestamped SQLite + JSON backups with 14-day retention
  - `./scripts/restore.sh` — Restore from `.json` or `.sqlite` backup
- **Automated Releases (GitHub Actions)**: [`.github/workflows/release.yml`](.github/workflows/release.yml) builds the dashboard once and compiles one Linux binary per architecture. Each Docker image uses the executable from the verified `amd64` or `arm64` release tarball. The workflow publishes a GitHub Release with tarballs and SHA-256 checksums and pushes the multi-arch image to `ghcr.io/khushveer007/ai-relay-gateway-rust` when any of the following conditions apply.
  - A PR labeled `release:patch`, `release:minor`, or `release:major` is merged into `main` (auto-bumps `Cargo.toml`, `Cargo.lock` and `web/package.json`, commits, and tags),
  - You manually run the **Release** workflow (`Actions → Release → Run workflow`) with a `bump` (`patch`/`minor`/`major`/`current`) or explicit `version`, or
  - You push a `v*` git tag.

---

## 🧪 Development & Verification

CI cancels superseded runs for the same pull request. Three jobs run in parallel on each PR.

- The test job builds the dashboard while compiling Rust tests. It waits for both builds to succeed before running `cargo test --all-targets` so integration tests can serve the generated assets.
- The lint job checks formatting and runs Clippy.
- The dependency audit checks `Cargo.lock` against RustSec advisories.

Pushes to `main` also pass the built dashboard to a separate job that runs `cargo bench --no-run`. Tests, linting and optimized benchmarks each use a separate Rust cache.

```bash
# Frontend typecheck & production build
cd web && bun ci && bun run typecheck && bun run build && cd ..

# Rust formatting, strict Clippy lints, full unit & mock-upstream integration tests
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

# Run microbenchmarks
cargo bench --bench gateway_bench
```

---

## License

[MIT](LICENSE)
