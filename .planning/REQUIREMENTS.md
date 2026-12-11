# Requirements: AI Relay Gateway

**Defined:** 2026-12-10  
**Milestone:** HeroUI v3 console redesign  
**Core value:** Operators can configure, observe, and maintain the real gateway through a dense, accessible HeroUI console without losing any existing capability.

## v1 Requirements

### Design foundation

- [x] **DESIGN-01**: Every screen, including sign-in, has a GSD `UI-SPEC.md` contract before its implementation. The foundation contract covers information architecture, layout and type scales, surface and action hierarchy, component choices, responsive behavior, all view and overlay states, and browser acceptance checks. Later phases specify their page layouts, forms, tables, charts, and interactions before coding them.
- [x] **DESIGN-02**: Operators see HeroUI v3's default light and dark themes across the canvas, surfaces, controls, and portaled overlays. The console follows official `DESIGN.md` and design principles for semantic roles, 4px spacing, radius, elevation, typography, status, and focus, with restrained accents and no decorative gradients or blur.
- [x] **DESIGN-03**: Operators encounter consistent native HeroUI actions, form fields, tables, navigation overlays, dialogs, and feedback. Shared page layouts and domain components support dense scanning, progressive disclosure, semantic variants, and labeled loading, empty, error, validation, pending, and disabled states where applicable.

### Sign-in and navigation

- [x] **SHELL-01**: An admin can sign in by keyboard or pointer, see pending and invalid-password feedback, reload a valid session, sign out, and return to sign-in on expiry through the existing session and CSRF flow.
- [x] **SHELL-02**: An admin can reach all 12 views by desktop navigation, the mobile all-pages menu, or an existing hash link. Mobile quick access to Overview, Analytics, Providers, and Logs, browser back and forward, the active-page indicator, and skip to content work throughout the redesign.
- [x] **SHELL-03**: An admin can switch light and dark themes before and after sign-in. The existing `gw_theme` preference survives reloads, and first use takes the current system preference when no saved preference exists.

### Relay configuration

- [x] **CONF-01**: An admin can create, edit, enable, disable, and delete providers through the existing workflows, retaining all wire formats, protocol and key strategy, model mapping and allowlist, balance and recovery, timeouts, concurrency and circuit controls, usage, headers, drop rules, and initial key options.
- [x] **CONF-02**: An admin can test a provider connection from its form, fetch available models, and check provider balances with the existing responses and status feedback.
- [x] **CONF-03**: An admin can filter upstream keys by provider and status, bulk-add keys with duplicate feedback, edit alias, priority, weight and concurrency, activate or disable keys, test, check balances, recheck, and delete them. Existing key hints, runtime status, and secret handling are preserved.
- [x] **CONF-04**: An admin can inspect and create, edit, or delete routes where supported. They can set model patterns and route position and add, reorder and remove providers from the failover chain using a keyboard. Default-route restrictions and route precedence are preserved.
- [x] **CONF-05**: An admin can create, edit, disable, and revoke gateway keys with optional route binding, rate and concurrency limits. The generated secret remains a one-time reveal with a copy action. Prefix, status, last use, and Claude Code, Codex, OpenAI SDK and OpenCode examples remain available.
- [x] **CONF-06**: An admin can browse and search discovered models, see provider availability and active mappings, and inspect observed upstream model price matches and candidates.
- [x] **CONF-07**: An admin can browse catalog, override, and effective pricing, including base and long-context tiers, sync LiteLLM or OpenRouter with the existing options, and save supported manual price overrides using USD per million tokens.
- [x] **CONF-08**: An admin can inspect explicit and provider drop-list rules, create, edit, enable, disable and delete explicit global or provider-scoped rules, and test error classification with existing check inputs and results.

### Monitoring and administration

- [x] **OPS-01**: An admin can select the existing time ranges on Overview and inspect traffic, failovers, errors, latency, costs, model and provider summaries, health notices, and the key pool matrix, including refresh driven by the existing live events.
- [x] **OPS-02**: An admin can inspect Analytics & Cost for the existing time ranges, including spend, savings, projections, latency and TTFB, token use, model and provider breakdowns, and error and key failure data. Chart information remains distinguishable in both themes and available without color or a pointer alone.
- [x] **OPS-03**: An admin can read live and historical logs, pause and resume the live list, refresh, filter by status/provider/model, and load older rows using the existing cursor. The UI preserves SSE connection and reconnection feedback and merges matching live and durable rows without duplicating request IDs.
- [x] **OPS-04**: An admin can open request details and inspect attempt order, provider and key hints, model, status and errors, end-to-end and upstream/gateway timing, token use, and pricing provenance when present.
- [x] **OPS-05**: An admin can inspect gateway and provider health, key counts and circuit state, run provider probes, reset circuits, and see real results.
- [x] **OPS-06**: An admin can read and save the existing runtime settings with their limits and units, see the config version, and inspect the existing security and admin audit history.
- [x] **OPS-07**: An admin can download a SQLite backup, export the existing encrypted configuration bundle, and restore a valid JSON bundle through a keyboard-accessible file picker and explicit confirmation. They can cancel without altering configuration and see parse or server errors.
- [x] **OPS-08**: An admin can run the existing maintenance cycle and read its progress feedback and returned report.

### Release verification

- [x] **QA-01**: Browser evidence covers sign-in and all 12 views in both themes at representative phone, tablet, and desktop widths. Layouts retain key data and actions, keep overflow local to the relevant region, and handle overlays, long values, data-heavy views, and loading, empty, error and populated states.
- [x] **QA-02**: Automated accessibility checks and manual keyboard and screen-reader checks cover WCAG 2.1 AA concerns such as names, roles, contrast, focus, error announcements, motion, and target sizing. Dialog and mobile navigation focus is trapped and returned as appropriate. Wide data and charts remain usable without a pointer.
- [x] **QA-03**: Against an isolated Rust gateway and database, browser checks cover sign-in/expiry, all 12 hash routes, high-risk mutations, confirmed and canceled destructive actions, API errors, persisted settings, file transfers, and live SSE. Use real app data from the existing APIs and credentials suitable for verification, and redact secrets from evidence.
- [x] **QA-04**: The migrated frontend has no obsolete UI primitives, duplicated theme rules, unused temporary compatibility classes or unused dependencies. The frontend still uses React 19, TypeScript, Vite, and Tailwind CSS v4 and reuses existing business logic, DTOs, API client, and SSE wiring. Rust source, migrations, authentication, security mechanisms, and API contracts match the baseline.
- [x] **QA-05**: A clean `npm ci`, frontend typecheck and production build, existing Rust formatting/lint/regression and benchmark checks, and the existing Docker build targets pass. The built Rust binary and runtime image serve the embedded SPA and assets and support the same-origin admin API and SSE without a separate frontend runtime.

## v2 Requirements

None identified. Each existing frontend capability is in scope for this milestone.

## Out of Scope

| Change | Reason |
|--------|--------|
| Backend, database, proxy, security, authentication, or API changes | The existing gateway is the migration baseline. |
| New product features, routes, or mock runtime data | This release delivers a redesign with feature parity. |
| A bespoke theme, alternate frontend hosting, or framework replacement | HeroUI's default theme and the current frontend and deployment architecture are requirements. |

## Traceability

| Requirement | Phase | Status |
|-------------|-------|--------|
| DESIGN-01 | Phase 1 | Complete |
| DESIGN-02 | Phase 1 | Complete |
| DESIGN-03 | Phase 1 | Complete |
| SHELL-01 | Phase 1 | Complete |
| SHELL-02 | Phase 1 | Complete |
| SHELL-03 | Phase 1 | Complete |
| CONF-01 | Phase 2 | Complete |
| CONF-02 | Phase 2 | Complete |
| CONF-03 | Phase 2 | Complete |
| CONF-04 | Phase 2 | Complete |
| CONF-05 | Phase 2 | Complete |
| CONF-06 | Phase 2 | Complete |
| CONF-07 | Phase 2 | Complete |
| CONF-08 | Phase 2 | Complete |
| OPS-01 | Phase 3 | Complete |
| OPS-02 | Phase 3 | Complete |
| OPS-03 | Phase 3 | Complete |
| OPS-04 | Phase 3 | Complete |
| OPS-05 | Phase 3 | Complete |
| OPS-06 | Phase 3 | Complete |
| OPS-07 | Phase 3 | Complete |
| OPS-08 | Phase 3 | Complete |
| QA-01 | Phase 4 | Complete |
| QA-02 | Phase 4 | Complete |
| QA-03 | Phase 4 | Complete |
| QA-04 | Phase 4 | Complete |
| QA-05 | Phase 4 | Complete |

---
*Requirements defined: 2026-12-10*
