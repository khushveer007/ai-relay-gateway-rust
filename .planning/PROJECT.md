# AI Relay Gateway

## What This Is

AI Relay Gateway is a self-hosted Rust relay with an embedded web console for administrators who configure upstream providers and routing, manage client access, monitor traffic and cost, and maintain the gateway. The current milestone redesigns the entire console as a compact, responsive HeroUI v3 application. Administrators keep their existing workflows, integrations, and single-binary deployment.

## Core Value

Operators can configure, observe, and maintain the real gateway through a dense, accessible HeroUI console without losing any existing capability.

## Requirements

### Validated

These capabilities exist in the current application and establish the migration baseline.

- ✓ Password sign-in, session restoration and expiry handling, sign-out, hash navigation, mobile quick navigation, and persistent theme selection.
- ✓ Provider configuration and diagnostics, upstream API key management, gateway client key issuance and setup snippets, ordered routing, model discovery and pricing, and error classification rules and testing.
- ✓ Overview metrics, analytics and cost reporting, live and historical request logs, and provider health and circuit controls.
- ✓ Runtime settings, admin audit history, SQLite backup, encrypted configuration export and restore, and on-demand maintenance.
- ✓ Same-origin admin JSON and SSE with a frontend built to `web/dist` and served by the Rust gateway, including in the production container.
- ✓ Phase 1 established the console design contract and verified the shared HeroUI foundation, sign-in, navigation, and theme switching. [Phase 1 verification](phases/01-design-foundation-sign-in-and-navigation/01-VERIFICATION.md)
- ✓ Phase 2 migrated Providers, API Keys, Routes, Gateway Keys, Models & Pricing, and Error Rules and verified their workflows against the embedded gateway. [Phase 2 verification](phases/02-relay-configuration/02-VERIFICATION.md)
- ✓ Phase 3 migrated Overview, Analytics & Cost, Live Logs, Provider Health, Settings, and Backup & Restore and verified them against the embedded gateway, including UAT. [Phase 3 verification](phases/03-monitoring-and-administration/03-VERIFICATION.md)

### Active

- [ ] Specify each authenticated view's layout, component patterns, screen states, and interaction and verification rules before migration.
- [ ] Rebuild all 12 authenticated views using the shared HeroUI v3 controls and default theme.
- [ ] Preserve all existing operator workflows, page and data state, frontend business rules, and backend contracts.
- [ ] Verify visual consistency, functional parity, accessibility, responsiveness, both themes, and the existing production build pipeline. Remove superseded UI and styling after migration.

### Out of Scope

- Backend, schema, proxy, authentication, or security changes. The redesign uses the existing contracts.
- New gateway features, alternate frontend deployments, framework changes, or fabricated runtime data. The milestone covers presentation and interaction parity for the existing application.
- A bespoke brand theme. HeroUI's default theme provides the visual foundation in both modes.

## Context

- The checked-in [codebase map](codebase/ARCHITECTURE.md) documents the SPA, Rust asset embedding, admin API, and operational data flows. `web/src/App.tsx` registers 12 hash routes and owns sign-in, theme, and the authenticated `EventSource`. Each page owns its queries, forms, state, and mutations. `web/src/lib/api.ts` supplies DTOs, same-origin credentials, in-memory CSRF, and HTTP 401 handling.
- `web/src/components/console-ui.tsx` supplies the shared HeroUI components for migrated views. `web/src/components/ui.tsx` still serves legacy views, with its palette in `web/src/index.css` scoped to legacy views and notifications. The two dashboard views render charts with Recharts, including hardcoded colors and decorative area gradients that need to be replaced with theme-aware encodings.
- Preserve React 19, TypeScript, Vite, Tailwind CSS v4, npm, and the existing `web/dist` build target. Reuse Recharts and Lucide where required by the console rather than replacing their functional behavior. Confirm stable compatible v3 package versions and peer dependencies against official documentation and the npm lockfile when implementing.
- Official references reviewed during initialization: [HeroUI DESIGN.md](https://heroui.com/react/DESIGN.md), [Design Principles](https://heroui.com/en/docs/react/getting-started/design-principles), [Quick Start](https://heroui.com/docs/react/getting-started/quick-start), and [Dark Mode](https://heroui.com/docs/react/getting-started/dark-mode). The official `heroui-react` and `heroui-theming` skills and the HeroUI React MCP were used. Use version-matched installed component docs and theme CSS when available. Review the documented compound components before migrating them.

## Constraints

- **Visual system** — Use HeroUI's default semantic canvas, surfaces, status colors, focus, elevation, radius and 4px spacing rhythm. Use inherited typography, sentence-case headings, tabular metrics, and mono technical values. Group information by importance and use one primary action per context. Avoid decorative gradients, blur, stacked cards, excess rounding, and whitespace that hides useful data.
- **Composition** — Prefer documented HeroUI components and variants for interactions, forms, tables, feedback, and overlays. Use semantic HTML and Tailwind layout for shell navigation where a component would change the navigation semantics. Retain application-specific composition for charts, code snippets, and ordered provider chains.
- **Compatibility** — Preserve existing hash links, browser history, session and CSRF flows, `gw_theme` preference and initial system default, credential exposure rules, DTOs, API payloads, EventSource behavior, and form defaults, nulls and numeric semantics.
- **Deployment** — Keep the Vite build served from the Rust binary, with the same relative admin API and SSE endpoints. Build the web assets before Rust verification. Use GitHub Actions for release builds and publication, with local or CI builds used as regression checks only.
- **Quality** — Require UI specifications before implementation. Verify real-backend browser workflows, keyboard and assistive behavior, both themes, responsive layouts, frontend typecheck and build, Rust regressions, and Docker builds before accepting the milestone.

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| Adopt HeroUI v3 with its built-in light and dark theme | The user asked for a native HeroUI experience across the entire console. | Required |
| Establish a shared design contract, then deliver coherent operator workflows | Shell and shared semantics come first. Relay configuration and operations can then be verified as complete workflows. | Foundation verified in Phase 1, relay configuration in Phase 2, and monitoring and administration in Phase 3 |
| Preserve page data logic and the typed API client | The working Rust gateway and its contracts are the parity baseline. | Required |
| Finish with a full-console test on Rust-served assets | Integration and packaging regressions can survive checks against the Vite dev server alone. | Planned |

## Evolution

After each phase, reconcile active requirements against verification evidence, record new decisions, and update the description if the project has changed. At milestone close, revisit the core value, scope boundaries, and current context.

---
*Last updated: 2026-12-11 after Phase 3*
