---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# Codebase Structure

**Analysis Date:** 2026-12-10

## Directory Layout

```text
.
├── .cargo/                    # Dependency audit configuration
├── .github/workflows/         # CI and release automation
├── .planning/codebase/        # GSD codebase maps
├── assets/                    # Repository branding
├── benches/                   # Criterion benchmarks
├── deploy/                    # Caddy and systemd configuration
├── migrations/                # Numbered SQLx SQLite migrations
├── scripts/                   # Server deployment and database operations
├── src/                       # Rust library and executable
│   ├── main.rs                # Tokio CLI and server lifecycle
│   ├── lib.rs                 # Library exports and Axum composition
│   ├── config.rs              # Startup configuration
│   ├── state.rs               # Shared application state
│   ├── crypto.rs              # Encryption, hashing and redaction
│   ├── static_assets.rs       # Embedded dashboard and SPA fallback
│   ├── admin/                 # Admin auth, management and operations API
│   ├── background/            # Request log writer and periodic workers
│   ├── db/                    # SQLite access and persisted model types
│   ├── domain/                # Routing, pricing, error policy and runtime state
│   ├── proxy/                 # Forwarding, wire formats and SSE
│   ├── security/              # Upstream URL policy, safe DNS and limits
│   └── upstream/              # Shared outbound client and provider helpers
├── tests/                     # Gateway integration tests
├── web/                       # Dashboard package
│   ├── dist/                  # Vite output consumed by rust-embed
│   ├── public/                # Static dashboard assets
│   ├── src/
│   │   ├── App.tsx            # Authenticated shell and hash navigation
│   │   ├── main.tsx           # React bootstrap
│   │   ├── index.css          # Tailwind imports and global theme styles
│   │   ├── components/       # Shared UI and toast provider
│   │   ├── lib/               # Admin JSON client, DTOs and formatting helpers
│   │   └── pages/             # Feature views
│   ├── index.html             # Vite HTML entry
│   ├── package.json           # Frontend dependencies and scripts
│   ├── tsconfig.json          # TypeScript compiler settings and aliases
│   └── vite.config.ts        # Build pipeline and development proxy
├── Cargo.toml                 # Rust package, library, binary and bench targets
├── Dockerfile                 # Web build, Rust build and runtime image stages
├── docker-compose.yml         # Container deployment topology
├── AGENTS.md                  # Repository engineering and verification rules
├── README.md                  # Usage, deployment and operations reference
├── ARCHITECTURE.md            # Repository system design reference
└── IMPLEMENTATION_PLAN.md     # Repository milestone reference
```

## Directory Purposes

| Directory | Purpose and contents | Key files |
|-----------|----------------------|-----------|
| `src/` | Keep process startup, HTTP composition, configuration, shared state, crypto, and static serving at the crate root. | `src/main.rs`, `src/lib.rs`, `src/config.rs`, `src/state.rs`, `src/crypto.rs`, `src/static_assets.rs` |
| `src/admin/` | Group Axum routes by feature. Keep auth and common error conversion in the router module, provider/key operations in providers, route/rule/gateway-key management in routing, price catalog actions in prices, and observability and maintenance in ops. | `src/admin/mod.rs`, `src/admin/providers.rs`, `src/admin/routing.rs`, `src/admin/prices.rs`, `src/admin/ops.rs` |
| `src/proxy/` | Keep forwarding and failover orchestration separate from wire-format transformations and stream parsing. | `src/proxy/forward.rs`, `src/proxy/formats.rs`, `src/proxy/sse.rs`, `src/proxy/mod.rs` |
| `src/domain/` | Keep route resolution, model globbing, error classification, pricing, and live runtime policy together. | `src/domain/routing.rs`, `src/domain/model_map.rs`, `src/domain/error_rules.rs`, `src/domain/pricing.rs`, `src/domain/runtime.rs`, `src/domain/mod.rs` |
| `src/db/`, `migrations/` | Keep shared SQLite access, model definitions, config loaders and backup/import routines under `src/db/`. Maintain schema and data changes as embedded SQL migrations. Feature-specific SQL also lives in admin handlers. | `src/db/mod.rs`, `src/db/models.rs`, `migrations/0001_init.sql`, `migrations/0002_enable_image_formats.sql`, `src/admin/routing.rs` |
| `src/upstream/`, `src/security/` | Centralize outbound HTTP and provider-management calls in upstream. Keep network destination checks, DNS filtering, and window limits in security. | `src/upstream/mod.rs`, `src/security/mod.rs` |
| `src/background/` | Keep the task registry and worker loops together with callable maintenance functions used by admin endpoints. | `src/background/mod.rs`, `src/admin/ops.rs` |
| `web/src/pages/` | Keep page-specific controls, state, and API calls with the corresponding feature screen. Register screens and navigation in the app shell. | `web/src/pages/ProvidersPage.tsx`, `web/src/pages/LogsPage.tsx`, `web/src/pages/ModelsPricingPage.tsx`, `web/src/App.tsx` |
| `web/src/components/`, `web/src/lib/` | Keep reusable presentation controls and toast behavior in components, shared fetch/DTO definitions and display formatting in lib, and global tokens and styles in the CSS entry. | `web/src/components/ui.tsx`, `web/src/lib/api.ts`, `web/src/lib/format.ts`, `web/src/index.css` |
| `web/public/`, `assets/` | Keep dashboard assets copied by Vite under `web/public/` and repository branding under `assets/`. | `web/public/favicon.svg`, `web/vite.config.ts`, `assets/logo.svg`, `README.md` |
| `tests/`, `benches/` | Exercise the assembled router with temporary SQLite and mock upstreams. Benchmark routing, selection, payload and SSE helpers. | `tests/integration.rs`, `benches/gateway_bench.rs`, `Cargo.toml` |
| `deploy/`, `scripts/`, `.github/workflows/` | Keep host service and reverse-proxy templates in deploy, operational scripts in scripts, and CI and publishing jobs in GitHub Actions. | `deploy/ai-relay-gateway.service`, `deploy/Caddyfile`, `scripts/deploy-ubuntu.sh`, `scripts/install.sh`, `scripts/upgrade.sh`, `scripts/backup.sh`, `scripts/restore.sh`, `.github/workflows/ci.yml`, `.github/workflows/release.yml` |

## Key File Locations

**Entry Points**

- `main` dispatches Clap subcommands and runs the server with Tokio. `src/main.rs:108`
- `build_router` wires API routes, probes, and static fallback. `src/lib.rs:65`
- `admin_router` composes protected feature routers and the session endpoints. `src/admin/mod.rs:343`
- Vite's HTML entry mounts React, and the app shell chooses the page based on the URL hash. `web/index.html`, `web/src/main.tsx`, `web/src/App.tsx`

**Configuration**

- Rust package, targets and dependency pins. `Cargo.toml`, `Cargo.lock`
- Startup environment parsing and guardrails, persisted settings defaults, and settings handlers. `src/config.rs`, `src/db/models.rs`, `src/admin/ops.rs`
- Frontend scripts and dependencies, compiler aliases, and bundling and development proxy. `web/package.json`, `web/package-lock.json`, `web/tsconfig.json`, `web/vite.config.ts`
- Container build and deployment, native service/reverse proxy, dependency audit policy and automated release. `Dockerfile`, `docker-compose.yml`, `deploy/ai-relay-gateway.service`, `deploy/Caddyfile`, `.cargo/audit.toml`, `.github/workflows/release.yml`

**Core Logic**

- Proxy request/response lifecycle, wire-format model rewriting and stream handling. `src/proxy/forward.rs`, `src/proxy/formats.rs`, `src/proxy/sse.rs`
- Route precedence, model alias mapping, error decisions, key/circuit state, and price capture. `src/domain/routing.rs`, `src/domain/model_map.rs`, `src/domain/error_rules.rs`, `src/domain/runtime.rs`, `src/domain/pricing.rs`
- Pool, snapshot assembly, persisted types, storage operations and runtime publication. `src/db/mod.rs`, `src/db/models.rs`, `src/state.rs`
- Shared browser API and the admin route groupings behind it. `web/src/lib/api.ts`, `src/admin/mod.rs`, `src/admin/providers.rs`, `src/admin/routing.rs`, `src/admin/prices.rs`, `src/admin/ops.rs`

**Testing**

- Extend the integration harness for behavior across request, database, or upstream boundaries. It constructs the production router with a temporary SQLite database, starts mock upstreams and exercises handlers through Tower. `tests/integration.rs`, `src/lib.rs`
- Put focused unit checks beside the relevant policy or parser using inline `#[cfg(test)]` modules. Keep Criterion microbenchmarks in the dedicated benchmark target. `src/domain/routing.rs`, `src/proxy/sse.rs`, `benches/gateway_bench.rs`, `Cargo.toml`
- Follow the frontend typecheck and build checks and Rust format, Clippy, test, and bench compilation checks in CI. `web/package.json`, `.github/workflows/ci.yml`, `AGENTS.md`

## Naming Conventions

**Files**

- Use snake_case for Rust modules, with `mod.rs` for directory-based modules and named feature files under them. `src/admin/mod.rs`, `src/admin/providers.rs`, `src/domain/error_rules.rs`
- Use PascalCase and the `Page.tsx` suffix for dashboard screens. Use lowercase descriptive names for shared UI and helper modules. `web/src/pages/GatewayKeysPage.tsx`, `web/src/components/ui.tsx`, `web/src/lib/api.ts`
- Use numbered, descriptive snake_case SQL migration filenames and lowercase hyphenated shell-script names as appropriate. `migrations/0002_enable_image_formats.sql`, `scripts/deploy-ubuntu.sh`

**Directories**

- Use lowercase directories named for crate responsibilities or UI roles. Keep published Rust module declarations in their corresponding crate root or `mod.rs`. `src/lib.rs`, `src/domain/mod.rs`, `src/proxy/mod.rs`, `web/src/pages/`, `web/src/components/`
- Use the configured `@/` alias to import from `web/src/` across frontend directories. Keep the TypeScript and Vite alias definitions aligned. `web/tsconfig.json`, `web/vite.config.ts`, `web/src/App.tsx`

## Where to Add New Code

**New Feature**

| Feature | Implementation | Verification and companions |
|---------|----------------|------------------------------|
| Proxy endpoint or wire format | Extend `src/db/models.rs` and `src/proxy/formats.rs` for format types and request adapters, `src/domain/routing.rs` for eligibility, and `src/proxy/forward.rs` for orchestration. Put incremental SSE or usage parsing in `src/proxy/sse.rs`. | Extend `tests/integration.rs`. For a changed format default, align `src/admin/providers.rs` with `web/src/pages/ProvidersPage.tsx` and add a numbered migration following `migrations/0002_enable_image_formats.sql`. |
| Routing, classifier or pricing rule | Put decisions in `src/domain/routing.rs`, `src/domain/model_map.rs`, `src/domain/error_rules.rs` or `src/domain/pricing.rs`. Keep stored input and snapshot building in `src/db/models.rs` and `src/db/mod.rs`. | Add focused cases beside the policy and gateway cases in `tests/integration.rs` when the HTTP behavior changes. |
| Admin endpoint | Add it to the matching feature router under `src/admin/`. Register a new feature router with the protected composition in `src/admin/mod.rs`. Use the commit, reload and audit pattern in `src/admin/routing.rs` for configuration mutations. | Update DTOs in `web/src/lib/api.ts` and the matching page under `web/src/pages/`. Cover auth and persisted behavior in `tests/integration.rs`. |
| Schema change | Add a migration under `migrations/` and adapt the relevant types, row parsers, and snapshot loader in `src/db/models.rs` and `src/db/mod.rs`. Treat applied migrations as immutable. | Cover upgraded data in `tests/integration.rs` and check configuration backup/restore paths in `src/db/mod.rs` for durable configuration changes. `AGENTS.md` |
| Background or operational job | Register scheduled work in `src/background/mod.rs` and put its persistence or provider calls in `src/db/mod.rs` or `src/upstream/mod.rs`. Expose a manual action through `src/admin/ops.rs` when applicable. | Reuse cancellation and batching patterns in `src/background/mod.rs` and add lifecycle or persistence coverage to `tests/integration.rs` where applicable. |

**New Component/Module**

- Add a dashboard screen under `web/src/pages/` and follow the named page exports. Add its view ID, navigation metadata, and render branch in `web/src/App.tsx`. `web/src/pages/HealthPage.tsx`, `web/src/App.tsx`
- Extend shared UI primitives and toast behavior in `web/src/components/ui.tsx`. Place app-wide tokens and theme changes in `web/src/index.css`. `web/src/components/ui.tsx`, `web/src/index.css`
- Declare a Rust submodule in its parent and place the implementation beside related behavior. Follow the module declarations and boundaries in `src/domain/mod.rs` and `src/proxy/mod.rs`. `src/lib.rs`, `src/domain/mod.rs`, `src/proxy/mod.rs`

**Utilities**

- Put shared browser request logic and DTOs in `web/src/lib/api.ts`. Put presentation formatting such as money, time, size, and counts in `web/src/lib/format.ts`. `web/src/lib/api.ts`, `web/src/lib/format.ts`
- Reuse cryptographic and redaction helpers, URL/rate-limit primitives, and the outbound client at their existing boundaries. `src/crypto.rs`, `src/security/mod.rs`, `src/upstream/mod.rs`

## Special Directories

| Directory | Purpose | Generated | Committed |
|-----------|---------|-----------|-----------|
| `web/dist/` | Vite production assets consumed by `rust-embed`. | Yes | Only the `web/dist/.gitkeep` placeholder. `web/vite.config.ts`, `src/static_assets.rs`, `.gitignore` |
| `target/` | Cargo build and test artifacts. | Yes | No. `.gitignore`, `Cargo.toml` |
| `web/node_modules/` | Local npm dependency installation. | Yes | No. `.gitignore`, `web/package-lock.json` |
| `data/` | Default local SQLite data directory and WAL sidecars. The directory is created when the configured database path is opened. | At runtime | No. `.gitignore`, `src/config.rs`, `src/db/mod.rs` |
| `migrations/` | Authored SQL embedded and applied through SQLx. | No | Yes. `migrations/0001_init.sql`, `migrations/0002_enable_image_formats.sql`, `src/db/mod.rs` |
| `.planning/codebase/` | GSD mapper output. | Generated by the mapping workflow | Orchestrator-managed. `.planning/codebase/ARCHITECTURE.md`, `.planning/codebase/STRUCTURE.md` |

---

*Structure analysis: 2026-12-10*
