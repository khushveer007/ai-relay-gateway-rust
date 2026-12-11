---
phase: "4"
slug: whole-console-verification-and-packaging
status: approved
reviewed_at: 2026-12-11T06:45:04Z
shadcn_initialized: false
preset: heroui-default
created: 2026-12-11
---

# Phase 4 — UI Design Contract

Verify sign-in and the 12 authenticated console views against their approved contracts in the embedded Rust gateway. Retire the remaining compatibility layer and verify responsive layout, accessibility, operator workflow parity, and production packaging for QA-01 through QA-05. The shipped layouts, copy, theme, route hashes, and workflows inherit the approved Phase 1–3 contracts. [Phase 4 context](04-CONTEXT.md) · [Roadmap](../../../ROADMAP.md#phase-4-whole-console-verification-and-packaging) · [Requirements](../../v1.0-REQUIREMENTS.md#release-verification) · [Phase 1 contract](../01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md) · [Phase 2 contract](../02-relay-configuration/02-UI-SPEC.md) · [Phase 3 contract](../03-monitoring-and-administration/03-UI-SPEC.md)

## Design System

| Property | Value |
|---|---|
| Tool | HeroUI v3 with Tailwind CSS v4 in the existing React 19, TypeScript, and Vite application |
| Preset | Built-in HeroUI default light and dark themes. Apply the theme at the document root so overlays inherit it. Preserve `gw_theme` and the system preference on first use. |
| Component library | `@heroui/react` and `@heroui/styles` 3.2.9. Reuse the shared console components. |
| Charts | Existing Recharts with companion HTML data tables and shared values |
| Icon library | Existing Lucide React. Hide decorative icons from assistive technology. Give each icon-only control a specific accessible name and a tooltip where the approved contract calls for one. |
| Font | Existing Inter and system sans for UI, JetBrains Mono and system mono for technical values |

Use the installed theme CSS and the Phase 1–3 contracts to check the inherited hierarchy, radius, elevation, focus, density, and states. [Design guidance](../../../../DESIGN.md) · [Shared UI](../../../../web/src/components/console-ui.tsx) · [Shared charts](../../../../web/src/components/console-chart.tsx)

## Component Inventory

Enumerated by `node -p "Object.values(require('./web/node_modules/@heroui/react/package.json').exports).filter(entry => String(entry.import).startsWith('./dist/components/') && String(entry.import).endsWith('/index.js')).length"` — 87 components — `@heroui/react`@3.2.9 — 2026-12-11.

The independent filesystem count from `rg --files --no-ignore web/node_modules/@heroui/react/dist/components | rg '/[^/]+/index\.js$' | wc -l` also returned 87. The inventory below highlights components used in the phase checks. Other installed exports remain available.

| Component | Import path | Use |
|---|---|---|
| Surface, Button, Tooltip | `@heroui/react` | Sign-in, primary actions, and named icon controls |
| Drawer, Dropdown, Modal, AlertDialog | `@heroui/react` | All-pages navigation, row action menus, edit forms, and explicit destructive confirmation |
| Form, Label, TextField, Input, Select, NumberField, FieldError | `@heroui/react` | Visible labels, validation, typed inputs, and linked descriptions. Preserve the labeled native restore file picker. |
| Table, Disclosure, ScrollShadow | `@heroui/react` | Named scroll regions, wide tables, and request-details disclosure |
| Alert, Chip, Skeleton, Spinner, EmptyState | `@heroui/react` | Scoped feedback for loading, stale, empty, pending, error, and completion states |
| Toast, Toast.Provider, toast | `@heroui/react` | Native transient status candidate. Apply the parity checks below before selecting it. |

## Spacing Scale

| Token | Value | Usage |
|---|---|---|
| xs | 4px | Icon and label gaps |
| sm | 8px | Compact controls, row internals, and toast stack gap |
| md | 16px | Phone gutters, field gaps, and toast edge gutters |
| lg | 24px | Tablet gutters, section padding, and sign-in surface padding |
| xl | 32px | Desktop gutters and major groups |
| 2xl | 48px | Subsection breaks and mobile quick links |
| 3xl | 64px | Page-level spacing and baseline mobile chrome block |

Keep touch targets at least 44px in both dimensions on touch layouts and preserve device safe-area clearance. Keep the 384px sign-in surface maximum and 1280px shell content maximum. Keep authored spacing on the 4px grid and retain HeroUI internal geometry and focus offsets. [Design guidance](../../../../DESIGN.md) · [Phase 1 layout](../01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md#navigation-and-responsive-layout)

## Typography

| Role | Size | Weight | Line height |
|---|---|---|---|
| Labels, navigation, dense data, and chart labels | 14px | 400, with 600 for field and column labels and current navigation | 1.5 |
| Body and form input | 16px | 400 | 1.5 |
| Section heading and leading metric | 20px | 600 | 1.2 |
| Page and sign-in heading | 24px | 600 | 1.2 |

Use tabular figures for metrics, counts, limits, and prices. Keep technical values in the existing mono stack and preserve access to full long values by wrapping, local scrolling, disclosure, or the existing copy action.

## Color

| Role | Value | Usage |
|---|---|---|
| Dominant (60%) | `background` and `foreground` | Canvas and primary content |
| Secondary (30%) | `surface`, `surface-secondary`, `overlay`, `field`, and their foreground tokens | Sign-in surface, sidebar, mobile chrome, tables, panels, form fields, menus, dialogs, and toast surface |
| Accent (10%) | `accent`, derived focus, and the contrast-checked primary foreground | Single primary action per context, current-route marker, selected tabs and range, focus, and one leading chart series |
| Destructive | `danger` and `danger-foreground` | Confirmed destructive actions and actual errors |

Reserve accent for the sign-in or session retry button, the single primary action in each working context, the active route marker including More, the selected model or pricing tab, the selected time range, visible keyboard focus, and the leading requests or spend chart series. Use success and warning for their semantic statuses and pair every status with text or an accessible label. Keep the existing contrast-checked foregrounds for actions and status labels. Verify rendered contrast in both modes, including muted text and focus. Retain the native semantic radius and elevation. Use flat, opaque surfaces with the existing default theme.

## Copywriting Contract

Keep the approved copy for the existing screens, forms, and feedback. These examples anchor the Phase 4 checks. Read the corresponding view contract for the remainder of its copy. [Sign-in and shell copy](../01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md#copywriting-contract) · [Relay configuration copy](../02-relay-configuration/02-UI-SPEC.md#copywriting-contract) · [Monitoring and administration copy](../03-monitoring-and-administration/03-UI-SPEC.md#copywriting-contract)

| Element | Copy |
|---|---|
| Primary CTA | `Sign in to console` |
| Configuration actions | `Add Provider`, `Add Keys`, `Add Route`, `Create Gateway Key`, `Sync Prices Now`, and `Add Rule` |
| Monitoring and administration actions | `Refresh overview`, `Refresh analytics`, `Refresh logs`, `Refresh health`, `Save settings`, `Download SQLite backup`, `Export encrypted JSON`, and `Run maintenance` |
| Unpopulated sign-in | `AI Relay Gateway` and `Enter your admin password to sign in.` Keep the visible `Admin password` label. |
| Empty and filtered lists | Providers show `No providers yet` with `Add an upstream provider to start routing traffic.` Filtered logs show `No requests match these filters` with `Change or clear the filters.` |
| Empty charts | Overview shows `No traffic in this time range` with `Choose another range or send a request through the gateway.` Analytics identifies the affected metric and offers `Choose another range.` |
| Sign-in and expiry errors | `Incorrect admin password. Try again.` and `Your session expired. Sign in again to continue.` A failed session check keeps `Retry session check` available. |
| Load and save errors | `Couldn't load {resource}. Check the gateway connection and retry.` On a failed save, keep the draft, actionable error detail, and a way to retry. Settings uses `Couldn't save settings. Review the highlighted values or check the gateway response, then try again.` Preserve scoped stale and retry feedback where prior data exists. |
| Provider deletion | `Delete provider?` identifies the named provider and its API keys. Offer `Keep provider` and `Delete provider`. |
| Upstream key deletion | `Delete API key?` identifies the alias or masked hint. Offer `Keep key` and `Delete API key`. |
| Route deletion | `Delete route?` identifies the named route. Offer `Keep route` and `Delete route`. Default routes have no delete control. |
| Gateway key revocation | `Revoke gateway key?` explains that clients using the key lose access. Offer `Keep key` and `Revoke key`. |
| Error-rule deletion | `Delete error rule?` identifies the explicit rule. Offer `Keep rule` and `Delete rule`. Provider drop-list entries show `Managed in Provider`. |
| Configuration restore | `Restore configuration?` explains replacement of providers, upstream keys, routes, error rules, gateway keys, and model prices, plus settings included in the bundle. Offer `Keep current configuration` and `Restore configuration`. For an unreadable bundle, show `Couldn't read this configuration JSON. Choose a valid exported bundle.` |
| One-time gateway key and toast dismissal | `New Gateway Key Created (shown once)`, `Copy Key`, and `Dismiss notification` for the transient close control |

## Shared Layout and Interaction

- At 320px and 768px, preserve the sticky header, fixed quick bar, and All pages drawer. Keep the four quick links for Overview, Cost, Providers, and Logs, plus the More trigger. At 1440px, preserve the 240px grouped sidebar with live status and sign-out. Verify the transition at 1024px, including a resize while the drawer is open. Verify the drawer from both openers, current route and More indication, hash-preserving skip link, short-height scrolling, signed-out deep links, unknown hash fallback, and back/forward. Keep the main focus target and last interactive row clear of fixed chrome.
- At each viewport and in each theme, keep the page heading, main content, and primary action easy to find. Wrap toolbars and stack forms and chart groups when space requires it. Keep wide tables, report blocks, and snippets in named, keyboard-reachable local scroll regions. Preserve table headers, responsive scroll cues, and row actions for long names and dense values. Verify that dialog title and actions remain reachable while their body scrolls.
- Keep accessible names, linked validation, visible focus, and text or accessible labels on status icons. Test Tab, Shift+Tab, Enter, Space, and Escape where applicable, plus arrow keys for the menu, choice, and table interactions that support them. Verify initial focus, focus containment, focus return to a live opener, and the navigation focus handoff to main content. Explicit destructive confirmation starts on the safe action. Escape or the named safe action can cancel before submission, backdrop activation keeps the dialog open, and pending operations prevent duplicate submissions. Verify reduced motion and zoom reflow.
- Loading, stale, error, and empty feedback stays with the affected surface. Check first load, delayed success, genuine empty and filtered empty, populated and partial data, and failed load or mutation. Retain the last successful data where the inherited contract permits it, and keep retry and other independent sections usable. Verify long errors and fields with safe fixture values.

## View Contracts and Workflow Checks

Use each row as a visual hierarchy and workflow checkpoint in the real gateway. The shell checks apply to every authenticated view. [Registered hashes](../../../../web/src/routes.tsx) · [Shell and session](../../../../web/src/App.tsx)

| Surface and entry | Visual anchor and components | Workflow coverage |
|---|---|---|
| Sign-in at `/` when signed out | Centered sign-in surface with labeled password form and full-width CTA | Session check, retry after a check error, missing and rejected password, pending submission, keyboard sign-in, reload, sign-out, expiry, and sign-in from a preserved hash. Check theme before and after authentication. |
| Overview `#/overview` | Selected time range and traffic metrics lead charts, summaries, health notices, and the key pool | Select ranges, refresh and observe live updates. Inspect traffic, failovers, errors, latency, costs, model and provider summaries, and key pool states. |
| Analytics & Cost `#/analytics` | Spend and traffic summary leads chart figures and data tables | Change range and inspect costs, savings, projections, latency and TTFB, tokens, model and provider breakdowns, and failure data. Reach every chart data alternative by keyboard and compare its labels and values with the figure. |
| Live Logs `#/logs` | Connection status and filters lead the request list and detail disclosures | Pause, resume, refresh, filter by status, provider, or model, and load older rows. Open details for attempt order, key hints, status, timings, tokens, and pricing provenance. Observe disconnect, reconnection, and request ID deduplication across live and durable rows. |
| Provider Health `#/health` | Gateway health summary leads provider rows with named diagnostics | Read key counts and circuit states, run a probe and reset a circuit, inspect results and read back state. Exercise stale and failed diagnostics or refresh feedback. |
| Providers `#/providers` | Provider list and Add Provider lead the edit dialog and advanced disclosure | Create, edit, toggle, and delete a disposable provider. Retain all wire formats, protocol and key strategy, mapping and allowlist, balance, recovery, timeout and circuit controls, usage, headers, drop rules, and initial key options. Test connection, fetch models, and check balances with real result feedback. |
| API Keys `#/keys` | Provider and status filters lead the masked-key table and row menus | Bulk-add with duplicate feedback, edit alias, priority, weight, and concurrency, toggle status, test, check balance, recheck, and confirm or cancel deletion. Read back runtime state and masked hints. |
| Gateway Keys `#/gateway-keys` | Key list and Create Gateway Key lead a one-time result | Create, edit, disable, and revoke with optional route and rate or concurrency limits. Verify copy and one-time display with a disposable secret. Check prefix, last use, and Claude Code, Codex, OpenAI SDK, and OpenCode examples. |
| Routes `#/routes` | Ordered routes lead model-pattern and failover-chain editing | Create, edit, and delete a custom route. Use keyboard controls to add, move, and remove providers. Verify precedence, saved order, and default-route restrictions. |
| Models & Pricing `#/models` | Model and pricing tabs lead a searchable catalog and pricing table | Check discovery, availability, mappings, and observed price candidates. Verify catalog, override, and effective pricing with base and long-context tiers. Run supported LiteLLM and OpenRouter syncs and verify manual overrides, units, and saved precision. |
| Error Rules `#/rules` | Explicit and inherited rules lead the rule form and classification tester | Create, edit, toggle, and delete global or provider-scoped explicit rules. Verify inherited provider drop-list restrictions. Run the existing sample classification and inspect matched rule, action, cooldown, and reason. |
| Settings `#/settings` | Runtime settings form leads the config version and independent audit history | Trigger validation and rejected saves, persist a valid edit, reload and verify bounds, units, values, config version, and audit records through authenticated readback. |
| Backup & Restore `#/backup` | Backup download and configuration transfer actions lead the restore picker, confirmation, and maintenance report | Verify SQLite download and encrypted JSON export, keyboard file selection, local parse failure, gateway rejection, and a successful same-key restore on the isolated database. Check cancellation with zero write requests and preserved state. Run maintenance and inspect progress, full report, and last successful report after failure. |

## Toast Parity and Compatibility Cleanup

- D-01 inherits the current toast placement and behavior. Below 640px, keep 16px left and right gutters with the stack 80px above the bottom and clear of mobile navigation. From 640px, anchor the stack 16px from the right and bottom edges with a 384px maximum width. Keep the 8px stack gap and retain at most the five newest messages. Each message starts its 4200ms dismissal countdown when added and exposes a keyboard-operable control named `Dismiss notification`. Keep polite status announcement without moving focus. Clear notifications whenever auth leaves the signed-in state, including expiry and sign-out. Existing page errors and action results remain in their current inline regions. The only application call site currently clears notifications. Exercise timing and announcements with disposable status text during verification. [Legacy toast](https://github.com/khushveer007/ai-relay-gateway-rust/blob/5d027d9/web/src/components/ui.tsx) · [Auth cleanup](../../../../web/src/App.tsx)
- D-02 requires the planner to verify the installed HeroUI 3.2.9 API before choosing. The package supports placement, explicit timeout, a custom render function, and queue clearing. Its shipped defaults include a 4000ms timeout, paused timers under interaction or backgrounding, and React Aria alert semantics. Check whether a supported native configuration preserves the 4200ms behavior, D-01 placement, one polite announcement, and auth cleanup. If HeroUI cannot retain the announcement or timing behavior, move the minimal provider of about 40 lines to `web/src/components/console-ui.tsx` with semantic styling and the same status behavior. [HeroUI Toast API](https://heroui.com/docs/react/components/toast)
- D-03 and D-04 require zero references to legacy UI before deleting `web/src/components/ui.tsx`. Repoint any live `cn` consumer to the shared console composition or inline the class string. Remove direct `clsx` and `tailwind-merge` dependencies and regenerate the lockfile. Remove the `.legacy-view` and `.legacy-notifications` compatibility rules and their duplicate palette. Both the mobile quick bar and the drawer footer currently use `.pb-safe`, so retain it while those consumers exist. [Entry point](../../../../web/src/main.tsx) · [Styles](../../../../web/src/index.css) · [Frontend dependencies](../../../../web/package.json)

## Verification and Evidence

| Requirement | Acceptance evidence |
|---|---|
| QA-01, D-05, D-11, D-13 | Commit a single repeatable Playwright spec with Playwright and `@axe-core/playwright` as `web/` devDependencies. Sign in and visit all 13 surfaces in light and dark at 320px, 768px, and 1440px. Capture one redacted screenshot per combination for 78 screenshots. Record long, populated, loading, empty, error, partial, and overlay observations in the written results. Check document width, fixed chrome clearance, local overflow, and the retained action and data hierarchy. |
| QA-02, D-05–D-07, D-12 | Run axe on every matrix view with applicable WCAG 2.1 AA rules and record the results. Record separate manual keyboard and Orca checks on local Linux for names and roles, visible focus, announcements, contrast, reduced motion, and touch targets. Include both drawer openers, dialog cancellation and return, route focus handoff, wide data, charts, restore file selection, and transient toast behavior. Run the browser suite locally with the isolated gateway and database. Keep CI workflows as currently configured. |
| QA-03, D-13–D-14 | Run the workflow table against a real local Rust gateway with a disposable SQLite database, real API reads and writes, and verification credentials. For destructive workflows, record the canceled path with zero writes and unchanged readback, then confirm against a disposable resource and record the resulting state. Generate real relay traffic for SSE and observe the authenticated `/api/admin/events` stream, reconnection, and deduplication. Use controlled failures to exercise UI branches that require them and label those results so real-backend checks remain identifiable. After fixes, rerun the affected checks. |
| QA-04, D-01–D-04 | Check Phase 1–3 visual parity and zero consumers of obsolete UI and compatibility styles. Verify direct dependency cleanup and the lockfile. Use the milestone initialization commit `fb4d82b` to compare Rust source, migrations, auth, security, and server API contracts. Use the Phase 4 starting commit `3500a55` to verify parity of the typed admin client, DTOs, frontend business logic, and authenticated SSE wiring after cleanup. Preserve React 19, TypeScript, Vite, Tailwind CSS v4, and `web/dist`. |
| QA-05, D-08–D-10 | Run clean `npm ci`, `npm run typecheck`, and `npm run build` in `web/` before Rust verification. From the repository root run `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `cargo bench --no-run`. Build and smoke-test the native binary, and locally build and smoke-test the Docker `runtime` target for `linux/amd64` after Docker daemon access is available. Use the existing GitHub Actions release matrix for `linux/arm64` evidence. A local QEMU buildx check is optional if arm64 proof is needed before release. Local builds are for verification only. GitHub Actions owns release publication. |

For both the native binary and the runtime image, request the SPA HTML and verify that its JS and CSS references match the current build and load from the same origin. Then sign in and check `/api/admin/session` and the authenticated SSE stream at `/api/admin/events`. Serve the console and APIs from the gateway process alone. Record each artifact, platform, build result, and smoke result. Record unresolved Docker access or unavailable architecture evidence as outstanding.

In the written results, record the build revision, route, theme, viewport width, case, expected and observed behavior, status, and a safe evidence reference. Use disposable fixtures and redact passwords, plaintext keys, session and CSRF tokens, Authorization and Cookie values, request prompts, and backup contents from screenshots, traces, console output, and results. Use `[REDACTED]`, masked key hints, safe fixture names, counts, status codes, and readback booleans. Mask the one-time key and generated setup snippets before any capture. For downloads, record the attachment name, format, and verification result without including the file. [Prior evidence format](../03-monitoring-and-administration/03-03-BROWSER-EVIDENCE.md) · [Engineering rules](../../../../AGENTS.md) · [Asset embedding](../../../../src/static_assets.rs) · [Docker targets](../../../../Dockerfile) · [Release matrix](../../../../.github/workflows/release.yml)

## UI Considerations

Applicable state considerations resolved: 16 covered, 0 backstop, 0 unresolved.

| Category | Element(s) | Status | Resolution / Reason |
|---|---|---|---|
| Empty / no data | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Empty collections use each view's approved empty-state copy and next action. Empty charts identify the affected metric and offer the documented range or traffic action. |
| Loading / in-flight | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Loading and pending states stay with the affected surface, preserve the shell, and prevent duplicate submissions while delayed requests complete. |
| Error / failure | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Failed loads and mutations retain scoped actionable error detail, preserve last-good data where allowed, and keep retry or independent sections usable. |
| Populated / happy path | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Representative populated tables, charts, summaries, health rows, request details, forms, reports, and primary actions preserve the inherited hierarchy and keyboard access. |
| Partial / incomplete | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Partial responses and incomplete edits keep available rows or fields visible, mark the affected region, and leave unrelated sections usable. |
| Overflow / truncation | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Wide tables, report blocks, charts, and snippets use named keyboard-reachable local scrolling, wrapping, disclosure, or existing copy actions. Fixed chrome does not create page-wide overflow. |
| Zero / one / many | Overview, Analytics, Logs, Health, Providers, API Keys, Gateway Keys, Routes, Models, Error Rules, Settings, Backup & Restore | ✅ covered | Collection layouts and copy read correctly at zero, one, and many items, including filtered results and default-route restrictions. |
| Empty / no data | Sign-in and admin forms | ✅ covered | Unfilled forms retain visible labels, initial values, and the approved empty-state and next-step copy. |
| Loading / in-flight | Sign-in and admin forms | ✅ covered | Form submission and file transfer pending states remain visible, preserve the draft where applicable, and prevent duplicate actions. |
| Error / failure | Sign-in and admin forms | ✅ covered | Validation and failed mutations keep linked field errors, actionable response detail, the draft, and a retry path. |
| Partial / incomplete | Sign-in and admin forms | ✅ covered | Partially completed forms retain entered values, identify missing or invalid fields, and keep independent form sections usable. |
| Long text | Sign-in and admin forms | ✅ covered | Long labels, errors, setup snippets, masked hints, and technical values wrap or scroll locally while preserving full-value access and accessible names. |
| Loading / in-flight | Responsive navigation shell | ✅ covered | The sticky header, quick bar, sidebar, and drawer remain stable while route content loads, and focus remains on the active route or main content handoff. |
| Error / failure | Responsive navigation shell | ✅ covered | Session, deep-link, and route failures retain recovery actions, preserve the shell where possible, and expose the documented retry or sign-in path. |
| Overflow / truncation | Responsive navigation shell | ✅ covered | Drawer and sidebar contents scroll locally at narrow widths and short heights. Long route labels reflow or truncate without clipping actions. |
| Long text | Responsive navigation shell | ✅ covered | Long route and status labels preserve accessible full names and reflow within the 240px desktop sidebar or mobile drawer. |

## Registry Safety

| Registry | Blocks used | Safety gate |
|---|---|---|
| None | None | Uses installed HeroUI and existing console components |

## Checker Sign-Off

- [x] Dimension 1 Copywriting
- [x] Dimension 2 Visuals
- [x] Dimension 3 Color
- [x] Dimension 4 Typography
- [x] Dimension 5 Spacing
- [x] Dimension 6 Registry Safety
- [x] Dimension 7 Inventory Provenance

Approval pending.
