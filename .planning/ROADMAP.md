# Roadmap: AI Relay Gateway

## Milestones

- 🚧 **v1.0 HeroUI v3 Console Redesign** - Phases 1–4. This is a planning milestone with no Git tag.

## Overview

Set the HeroUI v3 design contract and rebuild sign-in and navigation first. Migrate relay configuration, then monitoring and administration. Use the real local Rust gateway with an isolated SQLite database and test credentials for phase acceptance. Keep the existing page logic, typed admin API, session and CSRF flow, and authenticated SSE. Finish by verifying the full console on embedded production assets.

## Phases

- [ ] **Phase 1: Design Foundation, Sign-In and Navigation** - Specify the console and ship the HeroUI foundation and interactive shell.
- [ ] **Phase 2: Relay Configuration** - Migrate provider, key, routing, model, pricing, and error-rule workflows.
- [ ] **Phase 3: Monitoring and Administration** - Migrate dashboards, request logs, health, settings, and backup workflows.
- [ ] **Phase 4: Whole-Console Verification and Packaging** - Retire unused frontend code and verify parity, accessibility, and production packaging.

## Phase Details

### Phase 1: Design Foundation, Sign-In and Navigation

**Goal**: Operators can sign in, switch themes, and navigate the existing console through a compact, accessible HeroUI v3 shell.

**Depends on**: Nothing

**Requirements**: DESIGN-01, DESIGN-02, DESIGN-03, SHELL-01, SHELL-02, SHELL-03

**Success Criteria** (what must be TRUE):
  1. Before any redesign code, the accepted `UI-SPEC.md` describes sign-in, console information architecture, component and layout rules, responsive behavior, view and overlay states, and browser acceptance checks. Each authenticated view has its contract checked before its migration.
  2. The shell and shared compositions show HeroUI's default semantic surfaces, status colors, type, focus, and 4px spacing in both themes. Operators encounter consistently labeled controls, overlay actions, and loading, empty, error, validation, pending, and disabled states where applicable.
  3. Against the local gateway, an operator can sign in by keyboard or pointer, see pending and invalid-password feedback, reload a valid session, sign out, and return to sign-in on expiry.
  4. Desktop navigation, the mobile all-pages menu, and existing hash links reach all 12 views. The active indicator, browser back and forward, and skip-to-content focus work. Mobile quick access includes Overview, Analytics, Providers, and Logs.
  5. The operator can switch themes while signed out or signed in. The `gw_theme` preference survives reloads, first use follows the system preference, and portaled overlays match the selected theme.

**Plans**: 3 plans

**UI hint**: yes

Plans:
- [ ] 01-01: Make the official `https://heroui.com/react/DESIGN.md` concretely available to implementation agents by vendoring its contents without paraphrase to repository-root `DESIGN.md`, then add a concise pointer to that file in root `AGENTS.md` while preserving its existing guidance. Link to `DESIGN.md` and require reading it in the relevant `UI-SPEC.md` files. Run `/gsd-ui-phase 1` and review its `UI-SPEC.md` before code. Use the official guidance to specify information architecture, density, type and surface hierarchy, native components, responsive layouts, state and focus behavior, and browser checks. Define what the later per-view contracts must cover.
- [ ] 01-02: With the spec accepted, set up compatible HeroUI v3 packages and the default themes. Establish native HeroUI compositions for controls, forms, tables, dialogs, and feedback. Scope temporary legacy styles to unmigrated views and keep them off HeroUI overlays. Use `web/package.json`, `web/src/main.tsx`, `web/src/index.css`, and `web/src/components/ui.tsx` as the migration entry points.
- [ ] 01-03: Rebuild interactive sign-in and the shell in `web/src/App.tsx` using the shared foundation. Preserve `web/src/lib/api.ts` session and CSRF behavior, hash links, theme preference, and the authenticated `EventSource`. Check keyboard focus and mobile navigation on the local gateway. This plan wires navigation to the existing views. Their redesigns are assigned in Phases 2 and 3.

### Phase 2: Relay Configuration

**Goal**: Operators can configure upstreams and client access, order failover, and manage model prices and error rules through the redesigned console.

**Depends on**: Phase 1

**Requirements**: CONF-01, CONF-02, CONF-03, CONF-04, CONF-05, CONF-06, CONF-07, CONF-08

**Success Criteria** (what must be TRUE):
  1. An operator can create, edit, enable, disable, and delete providers with the existing options and defaults. Connection tests, model discovery, and balance checks display the gateway's responses and status feedback.
  2. An operator can filter and bulk-add upstream keys with duplicate feedback, edit key options, change activation, run diagnostics and balance rechecks, and delete keys. Lists and feedback retain hints and runtime status without exposing stored secrets.
  3. An operator can edit supported routes, set patterns and position, and add, reorder, or remove providers using a keyboard. Existing default-route restrictions and precedence hold. The operator can manage gateway keys with optional route binding and limits, copy a newly issued secret only at creation, and reach the existing setup examples.
  4. An operator can search discovered models and inspect provider availability, mappings, and upstream price matches and candidates. Catalog, override, and effective prices display base and long-context tiers, and the existing sync options and USD-per-million-token overrides work.
  5. An operator can inspect explicit and provider drop-list rules, manage explicit rules at their supported scopes, and see classification results from the existing check inputs.

**Plans**: 3 plans

**UI hint**: yes

Run `/gsd-ui-phase 2` and check that the phase `UI-SPEC.md` covers each view's forms, tables, overlays, responsive states, and interactions before its code changes. Refine the shared contract where these views need a common pattern. Preserve existing typed payloads, select options and empty values, and numeric defaults, units, validation, and null versus zero semantics. Verify saves and readback against the local gateway.

Plans:
- [ ] 02-01: Migrate Providers (`#/providers`) and API Keys (`#/keys`). Keep provider wire formats, advanced settings, initial keys, and diagnostics. Verify key filters, bulk-add feedback, status, and nullable concurrency controls. See `web/src/pages/ProvidersPage.tsx` and `web/src/pages/ApiKeysPage.tsx`.
- [ ] 02-02: Migrate Routes (`#/routes`) and Gateway Keys (`#/gateway-keys`). Verify keyboard failover reordering and default-route restrictions before testing key binding, nullable limits, and revocation. Preserve the one-time copyable key reveal and existing client setup examples. See `web/src/pages/RoutesPage.tsx` and `web/src/pages/GatewayKeysPage.tsx`.
- [ ] 02-03: Migrate Models & Pricing (`#/models`) and Error Rules (`#/rules`). Keep price provenance, sync choices, override units, and inherited rule semantics. Verify scoped rule editing and classification feedback using the existing endpoints. See `web/src/pages/ModelsPricingPage.tsx` and `web/src/pages/ErrorRulesPage.tsx`.

### Phase 3: Monitoring and Administration

**Goal**: Operators can monitor live traffic and cost, diagnose gateway health, and manage settings and backups with the redesigned console and real gateway data.

**Depends on**: Phase 2

**Requirements**: OPS-01, OPS-02, OPS-03, OPS-04, OPS-05, OPS-06, OPS-07, OPS-08

**Success Criteria** (what must be TRUE):
  1. An operator can select existing time ranges, inspect Overview metrics and key pools, and see data refresh from live events. Analytics & Cost retains spend, savings, projections, latency and TTFB, tokens, breakdowns, and failure data. Chart information is distinguishable in both themes and understandable without color or a pointer.
  2. An operator can pause, resume, refresh, filter, and load older request logs. The UI reports SSE connection and reconnection, and each request appears once when a live row becomes durable. Request details expose attempt order, provider and key hints, model, status, errors, timing, usage, and pricing provenance when present.
  3. An operator can inspect gateway and provider health, key counts, and circuit states, run a provider probe, and reset a circuit with visible gateway feedback.
  4. An operator can read and save runtime settings with the existing bounds and units, see the config version, and inspect the existing security and admin audit history.
  5. An operator can download the SQLite backup and encrypted configuration export, select a valid JSON bundle by keyboard, and restore it after confirmation or cancel without changes. Parse and server errors are visible. A maintenance run shows progress and the returned report.

**Plans**: 3 plans

**UI hint**: yes

Run `/gsd-ui-phase 3` and check that the phase `UI-SPEC.md` covers each view's charts or data layouts, forms, tables, overlays, responsive states, and interactions before its code changes. Refine the shared contract where needed. Use traffic through the configured local gateway and keep the existing API queries, time ranges, and SSE behavior.

Plans:
- [ ] 03-01: Migrate Overview (`#/overview`) and Analytics & Cost (`#/analytics`). Keep the charts in Recharts and restyle them with flat, theme-aware HeroUI semantic colors, contrast, and non-color distinctions. Provide keyboard and screen-reader access to their values. See `web/src/pages/OverviewPage.tsx` and `web/src/pages/AnalyticsPage.tsx`.
- [ ] 03-02: Migrate Live Logs (`#/logs`) and Provider Health (`#/health`). Keep the existing `App.tsx` event feed, connection state, cursor pagination, and request-ID deduplication. Verify request details, probes, and circuit reset against the gateway. See `web/src/pages/LogsPage.tsx` and `web/src/pages/HealthPage.tsx`.
- [ ] 03-03: Migrate Settings (`#/settings`) and Backup & Restore (`#/backup`). Preserve numeric bounds and units, audit and config-version data, file downloads, explicit restore confirmation, and maintenance results. Verify cancellation and restore errors on the isolated database. See `web/src/pages/SettingsPage.tsx` and `web/src/pages/BackupPage.tsx`.

### Phase 4: Whole-Console Verification and Packaging

**Goal**: Operators can use the entire redesigned console on the embedded gateway with existing behavior, responsive layouts, and accessible interactions on the supported production packages.

**Depends on**: Phase 2, Phase 3

**Requirements**: QA-01, QA-02, QA-03, QA-04, QA-05

**Success Criteria** (what must be TRUE):
  1. Browser evidence shows sign-in and all 12 views in both themes at representative phone, tablet, and desktop widths. Key data and actions stay reachable, overflow stays local, and overlays, long values, and loading, empty, error, and populated states remain usable.
  2. Automated accessibility checks and manual keyboard and screen-reader checks cover WCAG 2.1 AA concerns, including names, roles, contrast, focus, error announcements, motion, and target sizes. Dialogs and mobile navigation contain and return focus as appropriate. Operators can use wide data and charts without a pointer.
  3. On the isolated Rust gateway, redacted browser evidence covers sign-in and expiry, all 12 hash routes, high-risk mutations, confirmed and canceled destructive actions, API errors, persisted settings, file transfers, and live SSE updates and reconnection.
  4. The shipped console uses its HeroUI compositions and default theme across all migrated views. A source comparison finds zero consumers of retired controls or styles and confirms parity with the baseline Rust source, migrations, authentication, security, API contracts, and frontend data wiring.
  5. Clean frontend, Rust, and Docker checks pass for the existing build targets. Starting the built native binary and a built runtime image serves the embedded SPA and assets with working same-origin admin API and SSE using only the gateway process.

**Plans**: 3 plans

**UI hint**: yes

Plans:
- [ ] 04-01: Check the UI-SPEC artifacts from the first three phases against the delivered views. After confirming all consumers have migrated, remove retired frontend controls, duplicate theme rules, temporary compatibility classes, and unused dependencies. Review `web/src/components/ui.tsx`, `web/src/index.css`, and `web/package.json` against the actual imports and baseline contracts.
- [ ] 04-02: Run `npm ci`, `npm run typecheck`, and `npm run build` in `web/` before Rust verification. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `cargo bench --no-run`. Build and smoke-test the native Rust binary and runtime image for embedded assets, same-origin API, and SSE. Verify the existing Docker `linux/amd64` and `linux/arm64` targets through local or CI checks. Keep release publication with GitHub Actions. See `src/static_assets.rs`, `Dockerfile`, and `.github/workflows/release.yml`.
- [ ] 04-03: Run the full responsive, accessibility, and workflow matrix against the embedded console in the real local gateway with an isolated database. Use a browser and actual gateway API data, record redacted evidence, and rerun the affected checks after fixes.

## Progress

**Execution Order:** Phase 1 → Phase 2 → Phase 3 → Phase 4. Run the proposed plans in listed order within each phase.

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 1. Design Foundation, Sign-In and Navigation | v1.0 | 0/3 | Not started | - |
| 2. Relay Configuration | v1.0 | 0/3 | Not started | - |
| 3. Monitoring and Administration | v1.0 | 0/3 | Not started | - |
| 4. Whole-Console Verification and Packaging | v1.0 | 0/3 | Not started | - |
