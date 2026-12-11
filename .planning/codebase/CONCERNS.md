---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# Codebase Concerns

**Analysis Date:** 2026-12-10

## Tech Debt

### Config snapshot reloads couple routing, credentials, and pricing

- Snapshot loads issue nine separate SQLite reads, rebuild the price index, and publish through `ArcSwap`. The reads lack a shared transaction, and publication lacks ordering across concurrent reloads. Admin changes, background refreshes, and per-key state changes all use this path. `src/db/mod.rs:76`, `src/state.rs:56`, `src/domain/runtime.rs:451`, `src/admin/providers.rs:644`, `src/background/mod.rs:454`
- A reload can potentially mix rows from different commits or publish stale state after a newer reload. Each publication also synchronizes all live key health entries from the loaded snapshot. Several background and runtime call sites discard reload errors, so a successful database update can leave the in-memory view stale without a dedicated signal. `src/state.rs:78`, `src/domain/runtime.rs:76`, `src/domain/runtime.rs:451`, `src/background/mod.rs:224`
- Load configuration in one read transaction and serialize or otherwise order publication. Make reload failures observable and define how transient live health reconciles with persisted changes. Measure rebuild cost before splitting independently refreshed data. `src/db/mod.rs:76`, `src/state.rs:56`, `src/domain/runtime.rs:451`

### Admin and database modules concentrate unrelated changes

- The provider admin module owns CRUD, request validation, key management, model discovery, balance checks, and circuit operations. The database module combines snapshot assembly, logs, sessions, rollups, backup/restore, and legacy import. Split by operation boundary when changing these areas, keeping transactions and audit behavior with the operations they protect. `src/admin/providers.rs:26`, `src/db/mod.rs:76`, `src/db/mod.rs:401`, `src/db/mod.rs:889`, `src/db/mod.rs:1259`
- Admin handlers assemble response JSON alongside separately maintained TypeScript DTOs and defaults. A format or provider field change can compile on both sides while disagreeing at runtime. Start with contract tests for providers, logs, and settings. Pair format changes with backend defaults, dashboard defaults, and a new migration when upgrade compatibility requires it. `src/admin/providers.rs`, `src/admin/ops.rs`, `src/db/models.rs`, `web/src/lib/api.ts`, `web/src/pages/ProvidersPage.tsx`, `migrations/0002_enable_image_formats.sql`, `AGENTS.md`

### Container build can relax frontend lockfile enforcement

- The Docker frontend stage falls back from `npm ci` to `npm install`. If the strict install fails, the container can use a different dependency resolution from the frontend CI job. Require the committed lockfile and a successful `npm ci` in both builds, and use locked Cargo builds for release artifacts. `Dockerfile:4`, `Dockerfile:17`, `web/package-lock.json`, `Cargo.lock`, `.github/workflows/ci.yml:25`, `.github/workflows/release.yml:303`

## Known Bugs

### Automatic invalid-key transitions can remain in memory only

- The proxy applies a key-health change immediately and dispatches it for persistence. The persistence path checks the already-updated in-memory status, treats `Invalid` as protected, and skips the database write. A reload or restart can restore the old status. The same protection is important for keeping administrator-disabled keys disabled. `src/proxy/forward.rs:863`, `src/state.rs:63`, `src/domain/runtime.rs:61`, `src/db/models.rs:128`, `src/db/mod.rs:365`
- Explicit administrator disablement is available as an operational workaround. Give one code path ownership of the transition and preserve the database guard for concurrent administrator updates. `src/admin/providers.rs:1126`, `src/state.rs:63`, `src/db/mod.rs:365`

### Gateway-key concurrency excludes the lifetime of streamed responses

- The request handler owns the gateway-key permit. It returns the SSE response while the producer still holds the upstream-key permit, so gateway-key accounting stops when the handler returns. The gateway-key limit therefore covers stream setup but excludes active streams after that point. Provider-key limits still apply to their own streams. `src/proxy/forward.rs:222`, `src/proxy/forward.rs:668`, `src/proxy/forward.rs:990`
- Give the stream lifecycle ownership of the gateway-key permit as well. Keep permit release automatic on completion, errors, and disconnect. `src/proxy/forward.rs:45`, `src/proxy/forward.rs:1024`, `src/domain/runtime.rs:116`

### The 30-day analytics view loses history when raw logs expire

- The dashboard offers a 30-day range, while `/stats` aggregates raw `request_logs` and the default retention setting is 14 days. Once retention removes older raw rows, the endpoint omits their counts and costs even though the daily cost rollup preserves some of those metrics. The dashboard uses the selected range to project monthly spend, so missing days can lower the estimate. `web/src/pages/AnalyticsPage.tsx:33`, `web/src/pages/AnalyticsPage.tsx:60`, `src/admin/ops.rs:289`, `src/db/mod.rs:577`, `src/db/mod.rs:639`, `migrations/0001_init.sql:236`
- Retaining raw logs for the full reporting range can preserve detail at a storage cost. For a durable fix, combine completed-day rollups and the unrolled tail without double counting. Mark metrics such as latency and attempt actions as partial when the retained aggregates lack the required fields. `src/admin/ops.rs:310`, `src/admin/ops.rs:455`, `src/db/mod.rs:577`, `migrations/0001_init.sql:169`

## Security Considerations

### Upstream URL and network policy

- Private upstream access is opt-in. URL validation constrains schemes and rejects embedded credentials. The shared client validates resolved addresses and disables redirects. Keep these controls on by default and route management and forwarding traffic through the same egress policy. Prefer HTTPS for credential-bearing upstreams and add deployment-level egress restrictions where practical. `src/config.rs:83`, `src/security/mod.rs:55`, `src/security/mod.rs:105`, `src/upstream/mod.rs:52`, `src/proxy/forward.rs:431`

### Admin identity and proxy trust

- Admin sessions use hashed tokens, HttpOnly and SameSite cookies, and session-bound CSRF checks on protected mutations. Login rate limiting and audit attribution depend on forwarded identity when proxy trust is enabled. Use a controlled reverse-proxy boundary, derive client identity from trusted peers, and explicitly enable secure cookies for HTTPS deployments that bind the gateway to loopback. `src/admin/mod.rs:94`, `src/admin/mod.rs:124`, `src/admin/mod.rs:141`, `src/admin/mod.rs:268`, `src/config.rs:90`, `deploy/Caddyfile:8`

### Diagnostic text and backup handling

- Upstream diagnostics can reach persisted logs and live events. Error reason length is capped and some management paths redact the known upstream credential. Length limits alone do not protect sensitive text. Keep classification separate from display and persistence, and use a common sanitization policy for diagnostic sinks. `src/domain/error_rules.rs:194`, `src/proxy/forward.rs:817`, `src/proxy/forward.rs:955`, `src/state.rs:102`, `src/upstream/mod.rs:119`, `AGENTS.md`
- Provider credentials are encrypted and the backup endpoints are admin-protected. Treat database snapshots and configuration bundles as sensitive. Create artifacts in private storage with restrictive permissions from creation and guarantee temporary file cleanup on errors. The download handler removes its temp file on the normal read path, and the backup script applies restrictive permissions after creation. `src/crypto.rs`, `src/admin/mod.rs:343`, `src/admin/ops.rs:614`, `src/db/mod.rs:889`, `scripts/backup.sh:13`, `deploy/ai-relay-gateway.service:19`

## Performance Bottlenecks

### Buffered proxy responses can dominate memory and exceed the forwarding deadline

- Incoming bodies are buffered with a configurable limit of 16 MiB by default. Non-SSE success bodies and upstream error bodies are accumulated without an explicit response-size limit. The forwarding timeout wraps the send through headers, while the buffered body reads have no explicit deadline. Large responses can therefore raise memory use per in-flight request, and slow bodies can keep a request and its permits open beyond the intended timeout. Image-specific parsing shortcuts reduce CPU but still buffer the payload. `src/config.rs:94`, `src/proxy/forward.rs:278`, `src/proxy/forward.rs:509`, `src/proxy/forward.rs:583`, `src/proxy/forward.rs:686`, `src/proxy/forward.rs:747`, `src/upstream/mod.rs:52`
- Apply a shared deadline and byte ceilings to buffered upstream reads. Benchmark the full image path and preserve multipart bytes and the image usage-parsing fast path. Consider streaming successful payloads only where response inspection and the failover contract permit it. `src/proxy/forward.rs:598`, `src/proxy/forward.rs:686`, `src/proxy/formats.rs`, `benches/gateway_bench.rs:219`, `AGENTS.md`

### Live dashboard refresh amplifies SQLite reads

- Each live request-log event increments `liveTick`, which can cause the open Overview to request stats, health, and providers again. Stats performs seven separate queries over the selected raw-log range, including two expansions of the attempts JSON, and health counts the request log table. Bursty events can create overlapping dashboard loads and increase contention for the SQLite pool. `web/src/App.tsx:132`, `web/src/pages/OverviewPage.tsx:39`, `src/admin/ops.rs:289`, `src/admin/ops.rs:510`
- Coalesce live invalidations, deduplicate or cancel stale fetches, and profile query plans on realistic retained log volumes. Reuse rollups for metrics with compatible semantics and keep recent-event display independent of aggregate refreshes. `web/src/pages/OverviewPage.tsx:39`, `src/admin/ops.rs:289`, `src/db/mod.rs:577`, `migrations/0001_init.sql:137`

### Backup downloads use both disk and database-sized memory

- The admin download runs `VACUUM INTO` and reads the resulting SQLite file in full before sending it. Large backups can put pressure on temporary disk and process memory. Prefer streaming a private temporary artifact with cleanup tied to the download lifecycle, and keep the CLI file backup available for scheduled large snapshots. `src/admin/ops.rs:614`, `src/db/mod.rs:661`, `src/main.rs:150`, `scripts/backup.sh`

## Fragile Areas

### Proxy request and stream lifecycle

- `handle_proxy` owns routing, key selection, retry and circuit decisions, SSE commitment, usage accounting, and logging. Preserve passthrough fields and multipart payloads, keep retries before stream commitment, and retain the RAII cleanup paths. Refactor along attempt and committed-response boundaries with the current failover and disconnect assertions in place. `src/proxy/forward.rs:182`, `src/proxy/sse.rs:121`, `src/domain/runtime.rs:183`, `tests/integration.rs:334`, `tests/integration.rs:436`, `tests/integration.rs:588`, `AGENTS.md`
- The producer observes client disconnects when it sends, so a producer waiting for another upstream chunk may hold its permit until data arrives or the idle timeout expires. The existing disconnect test uses an upstream that keeps producing chunks. Test disconnect during a quiet stream and select on downstream closure while waiting for upstream input. `src/proxy/forward.rs:1024`, `tests/integration.rs:697`

### Graceful shutdown with active SSE

- The configured grace timeout wraps worker joins after the HTTP server finishes draining. Admin SSE sends keepalives, and neither that stream nor the proxy stream producer selects on the shutdown token. Long-lived connections can potentially extend shutdown beyond the configured grace period. Pass shutdown signals into long-lived responses, bound the end-to-end drain, and keep the log writer alive until stream finalization is complete or the deadline is reached. `src/main.rs:228`, `src/admin/ops.rs:721`, `src/proxy/forward.rs:1029`, `src/background/mod.rs:114`, `deploy/ai-relay-gateway.service:16`

### Backup and migration recovery

- The raw restore script stops an active systemd service, then copies the snapshot directly over the live database path and removes the WAL sidecars. A copy failure or an independently managed gateway can leave recovery incomplete. Verify and stage the snapshot before replacement, check that the database owner is stopped, preserve a rollback copy, and check readiness after restart. Keep released SQL migrations immutable. `scripts/restore.sh:26`, `src/db/mod.rs:67`, `migrations/0002_enable_image_formats.sql`, `AGENTS.md`
- Existing tests cover helper-level SQLite backup creation, JSON restore, key rotation, restart persistence, and the image-format migration. The shell restore lifecycle and rollback paths remain unverified by the repository suite. `tests/integration.rs:1104`, `tests/integration.rs:1368`, `scripts/restore.sh`, `.github/workflows/ci.yml`

## Scaling Limits

### Single SQLite writer and process-local coordination

- The WAL pool defaults to 16 connections and clamps configuration to 2–64. SQLite still serializes writes, so increasing the pool cannot remove contention among log batches, admin changes, key transitions, and retention work. Track busy time, write latency, and WAL growth under mixed load before increasing pool size. `src/config.rs:50`, `src/config.rs:116`, `src/db/mod.rs:32`, `src/db/mod.rs:401`, `src/db/mod.rs:577`
- Runtime health, circuit breakers, retry budgets, and limiters are local to a process. Multiple replicas would independently apply these decisions and maintain separate configuration snapshots. Define shared coordination and persistence semantics before treating replica count as a capacity control. `src/state.rs:31`, `src/security/mod.rs:141`, `src/domain/runtime.rs:415`

### Telemetry buffers trade durability for forwarding latency

- The request-log queue has 2,048 entries, the live event ring holds 512, and regular log batches flush at 64 entries or a 100 ms tick. A full log queue drops entries, a failed write clears the batch after logging an error, and lagged SSE subscribers can miss events. Usage and cost totals derived from the database can undercount if log persistence falls behind. `src/state.rs:31`, `src/state.rs:102`, `src/background/mod.rs:34`, `src/background/mod.rs:82`, `src/background/mod.rs:126`, `src/admin/ops.rs:721`
- Add queue occupancy, dropped-entry counters, and a durability policy before relying on the totals for reconciliation. Keep the request path nonblocking and bound any retries for transient database errors. `src/state.rs:102`, `src/background/mod.rs:126`, `src/admin/ops.rs:310`

### Maintenance throughput is bounded by worker cadence and probe duration

- The scheduled key/cache worker selects up to eight rechecks, eight balance refreshes, and four model refreshes each minute. Model refreshes run serially. Health probes use four concurrent slots per run and collect all eligible providers, so a slow or large fleet can lengthen a refresh cycle. Measure item age and cycle duration, then tune concurrency and work selection together. `src/background/mod.rs:34`, `src/background/mod.rs:136`, `src/background/mod.rs:361`, `src/background/mod.rs:401`, `src/background/mod.rs:459`, `src/background/mod.rs:509`

## Dependencies at Risk

### Rust audit exceptions rely on deployment and feature assumptions

- The checked-in RustSec policy exempts a transitive dependency associated with SQLx's MySQL support because the application uses SQLite, and a bundled SQLite advisory based on filesystem isolation. Recheck the feature graph and rationale on SQLx or deployment changes, keep database storage isolated, and remove each exception when the pinned dependency no longer needs it. `Cargo.toml:39`, `Cargo.lock`, `.cargo/audit.toml`, `.github/workflows/ci.yml:56`, `deploy/ai-relay-gateway.service:19`

### Dashboard dependencies lack an automated advisory gate in this workflow

- The frontend CI job typechecks and builds with audit disabled during install. The separate advisory gate covers Rust. Add a frontend lockfile advisory check and review frontend dependencies when updating the embedded dashboard. `web/package.json`, `web/package-lock.json`, `.github/workflows/ci.yml:12`, `.github/workflows/ci.yml:56`, `Dockerfile:4`

## Missing Critical Features

### Opt-in protocol translation lacks a client-format response adapter

- OpenAI Chat and Anthropic Messages translation converts a subset of request fields. The forwarder returns the resulting upstream response body or SSE in the upstream format. A client expecting its original response schema cannot reliably use a translated route. Document the current scope explicitly and keep mismatched routes opt-in until request, response, and stream adapters agree on supported features. Native-format routing preserves the passthrough contract. `README.md:40`, `src/domain/routing.rs:48`, `src/proxy/formats.rs:494`, `src/proxy/forward.rs:416`, `src/proxy/forward.rs:668`, `src/proxy/forward.rs:802`

### Readiness and metrics leave operational blind spots

- `/readyz` checks SQLite and reports loaded config version and provider count. `/healthz` reports process liveness, and the image health check uses that endpoint. Worker progress, log loss, and whether traffic has a viable route are outside those checks. Keep liveness cheap and expose those distinct operational signals without making readiness depend on every upstream. `src/lib.rs:29`, `src/lib.rs:38`, `src/background/mod.rs:57`, `src/state.rs:102`, `Dockerfile:42`

## Test Coverage Gaps

- **High priority. Proxy and key state.** Add coverage for automatic `Invalid` persistence across reload, gateway-key concurrency across the full stream lifetime, and permit release on a quiet-stream disconnect. Existing tests verify persisted exhausted/rate-limited status, provider-key concurrency, and key/circuit RAII in narrower cases. `tests/integration.rs:436`, `tests/integration.rs:588`, `tests/integration.rs:776`, `src/domain/runtime.rs:683`, `src/proxy/forward.rs`, `src/state.rs`
- **High priority. Reporting across retention.** Test that dashboard ranges reconcile completed days and current data, with no double counting at the rollup boundary. The integration suite checks that rollup protects and preserves old costs but has no coverage of `/stats` after that cleanup. `tests/integration.rs:1282`, `src/db/mod.rs:577`, `src/admin/ops.rs:289`, `web/src/pages/AnalyticsPage.tsx`
- **High priority. Shutdown and recovery.** Cover shutdown with active SSE, a queued log batch, and workers doing upstream I/O. Exercise installation and restore lifecycle in an isolated deployment smoke test. The integration harness starts the router with scheduled workers disabled, and CI builds the dashboard and tests Rust without exercising the service scripts. `tests/integration.rs:38`, `src/config.rs:132`, `src/main.rs:207`, `src/background/mod.rs:57`, `scripts/install.sh`, `scripts/restore.sh`, `.github/workflows/ci.yml`
- **High priority. Browser behavior and API contracts.** Add browser smoke coverage for sign-in, a protected mutation, session expiry, live event reconnection, and a data-heavy view. The SPA test checks served HTML, and frontend CI runs typecheck and build. Rapid range changes and live updates warrant explicit assertions for stale responses and overlapping loads. `tests/integration.rs:1262`, `web/package.json`, `.github/workflows/ci.yml:12`, `web/src/App.tsx:116`, `web/src/pages/OverviewPage.tsx:39`, `web/src/pages/AnalyticsPage.tsx:40`
- **Medium priority. Translation and performance.** Add mock-upstream contract coverage for translated requests, client-format responses, and stream events as adapter work lands. Measure end-to-end large images, sustained SSE, and SQLite contention alongside the existing function-level routing, key selection, classifier, rewrite, and usage-tap benchmarks. `src/proxy/formats.rs:494`, `tests/integration.rs`, `benches/gateway_bench.rs:169`, `benches/gateway_bench.rs:219`, `.github/workflows/ci.yml:51`

---

*Concerns audit: 2026-12-10*
