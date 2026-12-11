---
last_mapped_commit: 0b1f42175db610673c6de0998f41244b0f3ea503
last_mapped_at: 2026-12-10
---
# Coding Conventions

**Analysis Date:** 2026-12-10

## Naming Patterns

**Files**

- Use `snake_case.rs` for Rust modules and `mod.rs` as the module root for grouped code. Put feature handlers in their existing admin module and register its router alongside the other admin routers. See `src/domain/model_map.rs`, `src/admin/prices.rs`, and `src/admin/mod.rs`.
- Use `PascalCasePage.tsx` for dashboard pages and lowercase names for shared modules. See `web/src/pages/HealthPage.tsx`, `web/src/components/ui.tsx`, and `web/src/lib/format.ts`.
- Use zero-padded numeric prefixes and descriptive `snake_case` names for SQL migrations. Add a new numbered migration for released schemas and leave applied migrations intact. See `migrations/0001_init.sql`, `migrations/0002_enable_image_formats.sql`, and `AGENTS.md`.

**Functions and variables**

- Use `snake_case` for Rust functions, fields, and locals, `PascalCase` for types and enum variants, and `SCREAMING_SNAKE_CASE` for constants. Include the unit in numeric names when it matters, such as `threshold_tokens` and `cost_nano_usd`. See `src/domain/pricing.rs`.
- Use `camelCase` for frontend functions, local state, and state setters, `PascalCase` for components and types, and `SCREAMING_SNAKE_CASE` for module constants. Name custom hooks with `use`, as in `useToast`. See `web/src/pages/OverviewPage.tsx`, `web/src/pages/HealthPage.tsx`, and `web/src/components/ui.tsx`.

**Types and wire names**

- Derive Serde traits at the boundary. Keep Rust enum variant names idiomatic and set their external spellings with `#[serde(rename_all = ...)]` or per-variant `rename`. The wire format names are kebab-case, key status values are snake_case, and error actions are uppercase snake_case. See `src/db/models.rs`.
- Use `*DTO` interfaces for dashboard API records and string unions for enum-like values. Keep API fields in their JSON spelling, such as `uptime_s`, and model nullable fields explicitly. Use camelCase for UI-only values such as `liveTick`. See `web/src/lib/api.ts` and `web/src/pages/OverviewPage.tsx`.

## Code Style

**Formatting**

- Use standard `rustfmt` formatting for the Rust 2021 crate. CI checks it with `cargo fmt --all -- --check`. See `Cargo.toml` and `.github/workflows/ci.yml`.
- Match the frontend's two-space indentation, single-quoted TypeScript strings, semicolons, and trailing commas in multiline constructs. Typecheck with `npm run typecheck` and compile with `npm run build`. See `web/src/pages/HealthPage.tsx` and `web/package.json`.
- Use Tailwind utilities through shared primitives such as `Card`, `Button`, and `Badge`. Compose conditional classes with `cn`, which wraps `clsx` and `tailwind-merge`. Reuse the CSS variables for light and dark surfaces, foregrounds, and focus styles. See `web/src/components/ui.tsx` and `web/src/index.css`.
- Deployment scripts use Bash and `set -euo pipefail`. Match the existing script style for operational changes. See `scripts/backup.sh`, `scripts/restore.sh`, and `scripts/deploy-ubuntu.sh`.

**Linting**

- Run `cargo clippy --all-targets -- -D warnings` so lint checks include integration tests and benchmarks. See `.github/workflows/ci.yml`.
- Use strict TypeScript, `isolatedModules`, `noEmit`, and bundler module resolution. The config enables switch fallthrough checks and leaves the unused local and parameter checks disabled. No separate ESLint, Prettier, or Biome command is configured in the frontend package. See `web/tsconfig.json` and `web/package.json`.

## Import Organization

**Order**

1. Group Rust imports as standard library, external crates, then `crate::` imports, with blank lines between groups. Unit test modules commonly start with `use super::*;`. See `src/admin/prices.rs` and `src/domain/model_map.rs`.
2. In frontend pages, import React and external packages first, then local API, formatting, and UI modules. Mark type-only specifiers inline with `type` when sharing an import with values. See `web/src/pages/HealthPage.tsx` and `web/src/pages/OverviewPage.tsx`.

**Path aliases**

- Use `@/` for dashboard imports rooted at `web/src/`. Keep the TypeScript and Vite alias definitions in sync. The small bootstrap module uses relative imports for `App`, the toast provider, and global CSS. See `web/tsconfig.json`, `web/vite.config.ts`, and `web/src/main.tsx`.

## Error Handling

**Patterns**

- Return `AdminResult<impl IntoResponse>` from typed Axum admin handlers and use `?` for fallible calls. Use `AdminError` constructors for expected validation, conflict, or missing-item errors. The shared adapter returns a status and a JSON `error` field. See `src/admin/prices.rs` and `src/admin/mod.rs`.
- Use `anyhow::Result` for service setup and runtime operations that are propagated to a caller. Keep expected domain outcomes typed, such as `Option<&Route>` for route lookup and `PeekOutcome` for initial stream inspection. See `src/main.rs`, `src/state.rs`, `src/domain/routing.rs`, and `src/proxy/sse.rs`.
- Call `api.get<T>`, `api.post<T>`, `api.put<T>`, or `api.del<T>` for dashboard admin JSON requests. The client handles response parsing and represents HTTP failures as `ApiError` with a status and message. In interactive handlers, catch the error and show a toast. Reset loading or submitting state in `finally`. See `web/src/lib/api.ts` and `web/src/pages/HealthPage.tsx`.
- Return upstream client validation errors directly and allow stream failover only before the first meaningful SSE event reaches the client. Retain the request's unknown JSON fields during passthrough and keep multipart file parts untouched during model rewrites. See `src/proxy/forward.rs`, `src/proxy/sse.rs`, `src/proxy/formats.rs`, and `AGENTS.md`.

## Logging

**Framework**

- Use `tracing` and `tracing-subscriber` on the backend. The CLI initializes environment-filtered compact or JSON output, and the router applies `TraceLayer::new_for_http()`. See `src/main.rs` and `src/lib.rs`.

**Patterns**

- Use structured fields on application events, such as the error and batch count on failed log writes. Use `record_audit` for administrative audit entries, such as a catalog synchronization. Keep secrets and request content out of diagnostics and audit entries. See `src/background/mod.rs`, `src/db/mod.rs`, `src/admin/prices.rs`, and `AGENTS.md`.
- Use the shared toast provider for operator-facing feedback from UI actions. Its status region announces updates to assistive technology. See `web/src/components/ui.tsx` and `web/src/pages/HealthPage.tsx`.

## Comments

**When to comment**

- Record ordering, ownership, and unit-conversion invariants. Routing documents the precedence order, stream forwarding explains why dropping the response releases resources, and pricing fixtures show the expected unit arithmetic. See `src/domain/routing.rs`, `src/proxy/forward.rs`, and `src/domain/pricing.rs`.

**API documentation**

- Use Rust `///` comments for public behavior with non-obvious rules, such as model-mapping precedence and RAII permit lifetime. The sampled dashboard modules use typed parameters, descriptive names, and occasional `//` section comments. See `src/domain/model_map.rs`, `src/domain/runtime.rs`, `web/src/lib/format.ts`, and `web/src/components/ui.tsx`.

## Function Design

**Size and ownership**

- Keep units of policy independently callable. Admin handlers own HTTP extraction and response construction, while domain helpers take typed inputs and can run without an Axum request. Extract shared query paths when multiple handlers need the same operation. See `query_price_models` in `src/admin/prices.rs` and `resolve_route` in `src/domain/routing.rs`.
- Keep network awaits outside locks and database transactions. Read configuration through the `ArcSwap` snapshot and use RAII `KeyPermit` and `CircuitPermit` guards for request lifetimes and cancellation. See `src/state.rs`, `src/domain/runtime.rs`, `src/proxy/forward.rs`, and `AGENTS.md`.
- For configuration writes, validate inputs first, bind parameters with SQLx, bump the configuration version in the write transaction, commit, and then reload the runtime snapshot where applicable. See `import_prices` in `src/admin/prices.rs` and `src/state.rs`.

**Parameters and return values**

- Borrow read-only Rust inputs as `&str`, slices, or references to typed configuration. Use `Option` for absence and `Result` for failures that callers must handle. Destructure Axum `State`, `Query`, and `Json` extractors in handlers. See `src/domain/routing.rs`, `src/domain/pricing.rs`, and `src/admin/prices.rs`.
- Destructure typed React props and use typed local hooks for page state. Put reusable display conversions in `web/src/lib/format.ts` and use shared UI primitives. This refresh action shows the callback, async API call, toast, and reload pattern in `web/src/pages/HealthPage.tsx`.

```tsx
const resetCircuit = async (id: number, name: string) => {
  try {
    await api.post(`/providers/${id}/circuit/reset`);
    toast(`Reset circuit breaker for ${name}`, 'success');
    await load();
  } catch (e) {
    toast((e as Error).message, 'error');
  }
};
```

## Module Design

**Exports**

- Declare Rust feature modules in `mod.rs` and expose the functions used by adjacent layers or the integration crate. Keep internal handlers and helpers private. The public router builder lives at the library root. See `src/lib.rs`, `src/domain/mod.rs`, `src/proxy/mod.rs`, and `src/admin/prices.rs`.
- Use named exports for dashboard pages, DTOs, and UI primitives. The top-level `App` uses a default export and imports page modules directly. See `web/src/App.tsx`, `web/src/pages/HealthPage.tsx`, `web/src/lib/api.ts`, and `web/src/components/ui.tsx`.

**Barrel files and cross-layer changes**

- Rust groups submodules with `mod.rs`. Dashboard imports point to concrete modules such as `@/components/ui` and `@/lib/api`. See `src/admin/mod.rs` and `web/src/pages/HealthPage.tsx`.
- When adding a wire format, align the backend enum, frontend union, and provider defaults. If an endpoint changes format ownership, add an idempotent migration for compatible providers. Preserve the image-response fast path and build the dashboard before compiling a binary that embeds it. See `src/db/models.rs`, `src/admin/providers.rs`, `web/src/lib/api.ts`, `web/src/pages/ProvidersPage.tsx`, `migrations/0002_enable_image_formats.sql`, `src/proxy/formats.rs`, `src/proxy/sse.rs`, `src/static_assets.rs`, and `AGENTS.md`.
- Keep release builds and publishing in GitHub Actions. Follow the repository's release triggers and use the workflow's dashboard artifact handoff for native binaries. See `AGENTS.md` and `.github/workflows/release.yml`.

---

*Convention analysis: 2026-12-10*
