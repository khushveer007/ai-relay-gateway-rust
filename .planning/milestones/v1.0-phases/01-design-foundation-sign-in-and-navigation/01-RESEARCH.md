# Phase 1: Design Foundation, Sign-In and Navigation — Research

**Researched:** 2026-12-10

**Domain:** HeroUI v3 foundation and authenticated React console

**Confidence:** MEDIUM overall. HIGH for baseline source and direct probes. MEDIUM for integration recommendations pending implementation and browser acceptance.

<user_constraints>

## User Constraints

- Proceed with research without `CONTEXT.md` per the user's direction. Use the approved Phase 1 UI design contract. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:1-8,11-15,193-203] `status: approved` and `**Approval:** approved 2026-12-10`.
- Phase 1 covers shared compositions, sign-in, and the shell with all existing views and their workflows. Later phases own individual view migrations and their UI contracts. Preserve the Rust, SQLite, auth, API, and SSE contracts. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:13-15,140-157] “it still mounts the same 12 legacy views with the same props, queries, and workflows.”
- The research deliverable is this document. The user reserved the preexisting `.planning/STATE.md` worktree change. Security enforcement and pattern mapping are active and browser acceptance comes from the approved UI spec. [VERIFIED: .planning/config.json:22-26,45-53] `"pattern_mapper": true`, `"security_enforcement": true`, `"security_asvs_level": 1`, `"security_block_on": "high"`, `"nyquist_validation": false`.

</user_constraints>

## Project Constraints (from AGENTS.md)

- Read repository `DESIGN.md` before console planning or implementation. Build the frontend before bundling it into the gateway. Treat applied SQLx migrations as immutable and add a numbered migration only if future scoped work needs one. [VERIFIED: AGENTS.md:7-7,22-25,35-39] `[DESIGN.md](DESIGN.md)`, `web/`, `web/dist/`, `migrations/`.
- Preserve runtime safeguards. Keep locks and transactions outside network awaits, preserve RAII permit cleanup and the meaningful-event cutoff for failover, preserve unknown JSON and multipart parts, and keep SSRF protection on by default. Preserve wire-format upgrade compatibility, admin default alignment when introducing a wire format, and the image fast path plus gateway-overhead measurement. [VERIFIED: AGENTS.md:29-39] `ArcSwap`, `KeyPermit`, `CircuitPermit`, `ProviderCircuit::acquire_permit`, `HalfOpen`, `ClientError`, `CLIENT_ERROR`, `/v1/images/edits`, `allow_private_upstreams = true`, `WireFormat`, `/v1/images/*`, `openai-chat`, `src/admin/providers.rs`, `web/src/pages/ProvidersPage.tsx`, `looks_like_json_error`, `"data": [...]`, `UsageTap`, `gateway_overhead_ms`.
- Keep API keys, passwords, tokens, Authorization headers, and prompts out of logs. GitHub Actions owns all release publishing. A private local fixture build is for verification only. [VERIFIED: AGENTS.md:33-33,40-40] `Authorization`, `.github/workflows/release.yml`, `release:patch`, `release:minor`, `release:major`, `main`, `Release`, `workflow_dispatch`, `bump` / `version`, `v*`.
- Use the repository verification commands. [VERIFIED: AGENTS.md:42-52] `cd web && npm run typecheck && npm run build`, `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo bench --no-run`.

## Summary

Roadmap 01-01 can close as a verification-only task. The existing guide matched the public and commit-pinned upstream copies byte for byte on 2026-12-10. Both downloads returned HTTP 200. SHA-256 `29fb406ffad4e5a642a4fc2e6cc01de9ba9fb0df21c1474e85f990770ae8e2b9`. The pointer and design approval already exist. [VERIFIED: curl, cmp and sha256sum against heroui.com/react/DESIGN.md and raw.githubusercontent.com/heroui-inc/heroui/6c75c9c64d93325548f2c2affa98aa404bceba37/apps/docs/public/react/DESIGN.md] [VERIFIED: AGENTS.md:7-7; .planning/ROADMAP.md:39-42; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:11-15,193-203] `DESIGN.md`, `01-01`, `status: approved`.

Complete 01-02 with the matched HeroUI v3.2.9 pair after the package checkpoint. Establish root mode and a legacy CSS/notification boundary before 01-03. Keep the typed API as the network boundary, coordinate requests and SSE by session lifetime, and use a single route catalog for native links, selection, focus, and titles. Use the existing view mounts to verify parity. [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: react.dev/reference/react/useEffect] [VERIFIED: .planning/ROADMAP.md:39-42; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:109-138] `01-02`, `01-03`, `web/src/App.tsx`, `web/src/lib/api.ts`, `EventSource`.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Planning rationale |
|---|---|---|---|
| Sign-in feedback, focus and theme | Browser / Client | Browser storage for mode only | Keep UI state and prepaint resolution in the frontend. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:109-115,132-135] `gw_theme`, `light`, `dark`. |
| Session authority, CSRF, and event transport | API / Backend | SQLite for sessions and durable log history | Route guards and server token validation remain authoritative. The browser presents the result and owns EventSource lifetime. [VERIFIED: src/admin/mod.rs:258-334,343-356; src/db/mod.rs:529-548; src/admin/ops.rs:721-737] `.route("/session", get(handle_session))`, `.get("x-csrf-token")`, `FROM admin_sessions WHERE token_hash = ?`, `GET /api/admin/events`. |
| Hash routing, drawer, and legacy view mounts | Browser / Client | — | A local catalog owns routing. The shell owns focus and chrome, and views retain their queries. [VERIFIED: web/src/App.tsx:70-75,394-410; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:119-130] `readHashView`, `main-content`, `liveTick={liveTick}`, `liveLogs={liveLogs} sseConnected={sseConnected}`. |
| Production dashboard assets and same-origin fixture | Static assets served by Rust | API / Backend | Build frontend assets first and verify the running binary serves them from the same origin as the API. [VERIFIED: src/static_assets.rs:6-29; src/lib.rs:118-125] `#[folder = "web/dist/"]`, `"index.html"`, `.nest("/api/admin", admin_routes)`, `.fallback(serve_dashboard)`. |

<phase_requirements>

## Phase Requirements

| ID | Description | Research support |
|---|---|---|
| DESIGN-01 | Every screen, including sign-in, has a GSD `UI-SPEC.md` contract before its implementation. The foundation contract covers information architecture, layout and type scales, surface and action hierarchy, component choices, responsive behavior, all view and overlay states, and browser acceptance checks. Later phases specify their page layouts, forms, tables, charts, and interactions before coding them. [VERIFIED: .planning/REQUIREMENTS.md:11-11] | Byte comparison, approval, and later-view checklist. |
| DESIGN-02 | Operators see HeroUI v3's default light and dark themes across the canvas, surfaces, controls, and portaled overlays. The console follows official `DESIGN.md` and design principles for semantic roles, 4px spacing, radius, elevation, typography, status, and focus, with restrained accents and no decorative gradients or blur. [VERIFIED: .planning/REQUIREMENTS.md:12-12] | Root mode, CSS cascade, and portal verification. |
| DESIGN-03 | Operators encounter consistent native HeroUI actions, form fields, tables, navigation overlays, dialogs, and feedback. Shared page layouts and domain components support dense scanning, progressive disclosure, semantic variants, and labeled loading, empty, error, validation, pending, and disabled states where applicable. [VERIFIED: .planning/REQUIREMENTS.md:13-13] | Native composition and pattern mapper. |
| SHELL-01 | An admin can sign in by keyboard or pointer, see pending and invalid-password feedback, reload a valid session, sign out, and return to sign-in on expiry through the existing session and CSRF flow. [VERIFIED: .planning/REQUIREMENTS.md:17-17] | Typed session handling, current-session guards, and real fixture. |
| SHELL-02 | An admin can reach all 12 views by desktop navigation, the mobile all-pages menu, or an existing hash link. Mobile quick access to Overview, Analytics, Providers, and Logs, browser back and forward, the active-page indicator, and skip to content work throughout the redesign. [VERIFIED: .planning/REQUIREMENTS.md:18-18] | Route inventory and focus protocol. |
| SHELL-03 | An admin can switch light and dark themes before and after sign-in. The existing `gw_theme` preference survives reloads, and first use takes the current system preference when no saved preference exists. [VERIFIED: .planning/REQUIREMENTS.md:19-19] | Synchronous prepaint setup and one runtime owner. |

</phase_requirements>

## Standard Stack

| Use | Version and source | Direction |
|---|---|---|
| `@heroui/react` [WARNING: flagged as suspicious — verify before using.] | Stable `3.2.9`, published 2026-12-08. [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: registry.npmjs.org/@heroui%2freact/3.2.9] | Exact direct pin after approval. Use native compound components and default theme. |
| `@heroui/styles` [WARNING: flagged as suspicious — verify before using.] | Stable `3.2.9`, published 2026-12-08. [CITED: heroui.com/docs/react/getting-started/quick-start] [CITED: registry.npmjs.org/@heroui%2fstyles/3.2.9] | Exact direct pin matching React package. |
| Existing React, Tailwind, and Vite | [VERIFIED: web/package-lock.json:2602-2621,2785-2790,2896-2915] `"node_modules/react": {`, `"node_modules/react-dom": {`, `"version": "19.3.1"`, `"node_modules/tailwindcss": {`, `"version": "4.3.5"`, `"node_modules/vite": {`, `"version": "6.4.6"`. | Retain these resolved versions and existing TypeScript, Lucide, and Recharts. [VERIFIED: web/package.json:12-27] `"lucide-react": "^0.511.0"`, `"recharts": "^2.15.3"`, `"typescript": "^5.8.3"`, `"@tailwindcss/vite": "^4.1.4"`. |
| HeroUI peer resolution | [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: registry.npmjs.org/@heroui%2freact/3.2.9] Declared ranges are `react >=19.0.0`, `react-dom >=19.0.0`, `tailwindcss >=4.0.0`, `react-aria ^3.54.0`, `react-aria-components ^1.23.0`, `@internationalized/date ^3.12.4`. Styles peers on `tailwindcss >=4.0.0`. | npm's strict lock-only solve kept React/ReactDOM and Tailwind at baseline, with no nested copies of those three. Resolved React Aria `3.54.0`, React Aria Components `1.23.0`, and Internationalized Date `3.12.4`. [VERIFIED: npm install --package-lock-only --ignore-scripts --strict-peer-deps in a temporary copy of the web manifest and lock] |

After approval, run these commands in the web package. Verify the exact pair, intact peer resolution, only intended lockfile changes, and a clean `npm ci`. Compile the selected imports and build the real CSS before shell work. The browser smoke should catch chunk and CSS issues that a lock-only probe cannot exercise. [CITED: heroui.com/docs/react/getting-started/quick-start] [CITED: docs.npmjs.com/cli/v10/commands/npm-ci] [VERIFIED: web/package.json:6-10; web/vite.config.ts:22-32] `"typecheck": "tsc --noEmit"`, `"build": "vite build"`, `outDir: 'dist'`, `manualChunks`.

```bash
npm install --save-exact --strict-peer-deps @heroui/react@3.2.9 @heroui/styles@3.2.9
npm ls @heroui/react @heroui/styles react react-dom tailwindcss react-aria react-aria-components @internationalized/date
npm ci
npm run typecheck
npm run build
```

## Package Legitimacy Audit

| Package | Registry | Published | Weekly downloads | Source | Verdict and disposition |
|---|---|---|---:|---|---|
| `@heroui/react` [WARNING: flagged as suspicious — verify before using.] | npm | 2026-12-08 13:11:35.510Z | 1,178,050 | `github.com/heroui-inc/heroui` | `SUS` (`too-new`). Checkpoint required. [CITED: heroui.com/docs/react/releases/v3-2-9] |
| `@heroui/styles` [WARNING: flagged as suspicious — verify before using.] | npm | 2026-12-08 13:13:30.029Z | 924,937 | `github.com/heroui-inc/heroui` | `SUS` (`too-new`). Checkpoint required. [CITED: heroui.com/docs/react/getting-started/quick-start] |

The name-only legitimacy gate supplied the timestamp, download, and repository signals above. `npm view` confirmed stable latest and returned no output for `scripts.postinstall` on either selected version. The legitimacy gate returned `postinstall: null` for both. Neither package qualifies for the verified npm-package tag. Add one blocking `checkpoint:human-verify` before the batch install covering both packages. Review the cited first-party release, source repository, and package metadata, then rerun the name-only gate if time has passed. No recommended package was removed. A separate control passing `@version` as part of the name produced a lookup miss and was discarded. [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: registry.npmjs.org/@heroui%2freact/3.2.9] [CITED: registry.npmjs.org/@heroui%2fstyles/3.2.9] [VERIFIED: gsd-tools query package-legitimacy check --ecosystem npm @heroui/react @heroui/styles and npm view]

## Architecture Patterns

### System architecture

```text
Browser loads dashboard → prepaint root mode from saved preference or system
                         → check session on same origin → Rust session lookup → SQLite
                            ├─ valid → authenticated shell and one live stream
                            │           ├─ URL hash → route catalog → existing view + its queries
                            │           ├─ request log / key status → live props and refresh
                            │           └─ confirmed exit / current protected 401 → clear and close
                            ├─ anonymous → sign-in form → Rust login → session and CSRF
                            └─ check failure → retry control → check session
Root mode → shell, scoped legacy DOM, and HeroUI overlay portals
```

Proposed flow grounded in the approved behavior and current middleware. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:109-138; src/admin/mod.rs:225-264,267-334] `GET /session`, `POST /login`, `POST /logout`, `request_log`, `key_status`, `x-csrf-token`, `gw_theme`.

### Component responsibilities and pattern mapper

| Task | Read these sources | Direction |
|---|---|---|
| Build entry, legacy CSS and root prepaint | `web/src/main.tsx`, `web/src/index.css`, `web/index.html`, `web/vite.config.ts` | Keep StrictMode and existing Vite plugin. Install styles at the existing entry. Move legacy notifications inside an authenticated legacy boundary or scope their host separately. [VERIFIED: web/src/main.tsx:1-13; web/src/index.css:1-60; web/index.html:3-15; web/vite.config.ts:1-11] `import './index.css'`, `<React.StrictMode>`, `<ToastProvider>`, `@import "tailwindcss";`, `src="/src/main.tsx"`, `plugins: [react(), tailwindcss()]`. |
| Shared surface, data, forms, and overlays | `web/src/components/ui.tsx`, `web/src/pages/ProvidersPage.tsx`, `web/src/pages/GatewayKeysPage.tsx`, `web/src/pages/LogsPage.tsx` | Add a separate set of HeroUI compositions alongside the legacy module. Map header/action slots, old payload boundaries, secret reveal, and the log table's semantics without changing callers. [VERIFIED: web/src/components/ui.tsx:22-65,234-261,286-304; web/src/pages/ProvidersPage.tsx:234-257; web/src/pages/GatewayKeysPage.tsx:74-96; web/src/pages/LogsPage.tsx:16-32] `ToastProvider`, `role="dialog"`, `PageHeader`, `handleSave`, `route_id: routeId ? Number(routeId) : null`, `setNewKeySecret(res.key)`, `liveLogs`, `sseConnected`. |
| Shell, typed requests, and live props | `web/src/App.tsx`, `web/src/lib/api.ts`, `web/src/pages/OverviewPage.tsx`, `web/src/pages/LogsPage.tsx` | Keep session and stream ownership above routing and shared visuals. Tie legacy subtree and toasts to the active session. Check existing page queries keep firing with the same props. [VERIFIED: web/src/App.tsx:116-156,394-410; web/src/lib/api.ts:299-354; web/src/pages/OverviewPage.tsx:39-64; web/src/pages/LogsPage.tsx:16-22] `setUnauthorizedHandler`, `csrfToken`, `liveTick={liveTick}`, `liveLogs={liveLogs} sseConnected={sseConnected}`, `[range, liveTick]`. |
| Verification patterns | `tests/integration.rs`, `src/lib.rs`, `src/static_assets.rs`, `src/admin/ops.rs` | Reuse temporary DB and real auth patterns for the browser fixture. Check health, asset identity and a real streamed event separately. [VERIFIED: tests/integration.rs:38-50,947-1030; src/lib.rs:118-125; src/static_assets.rs:6-29; src/admin/ops.rs:721-737] `let dir = TempDir::new().unwrap();`, `test_admin_auth_csrf_ssrf_and_persistence`, `"/readyz"`, `"web/dist/"`, `GET /api/admin/events`. |

### Default theme and CSS ownership

- Import Tailwind first and HeroUI Styles immediately after. Set the root canvas with `bg-background text-foreground` and use corresponding foreground roles for elevated surfaces and overlays, including `bg-surface text-surface-foreground` and `bg-overlay text-overlay-foreground`. The published v3.2.9 stylesheet declares `@layer theme, base, components, utilities;` and imports the built-in theme in `layer(theme)`. Keep custom app styles local. Unlayered global rules can override normal layered styles. Check computed colors, focus, and bundle output. [VERIFIED: DESIGN.md:17-30,43-51] [CITED: heroui.com/docs/react/getting-started/quick-start] [CITED: developer.mozilla.org/en-US/docs/Web/CSS/@layer] [CITED: registry.npmjs.org/@heroui/styles/-/styles-3.2.9.tgz]
- Put `data-theme` and the matching mode class on `<html>` from a small synchronous head bootstrap before first paint. Parse only the two approved stored values, handle read and write failures independently, and use system mode for missing/invalid preference. Hydrate the app's one controller from the root selection and persist only explicit choices. Preserve theme through auth transitions. Drive Tailwind `dark:` from the same root with its documented selector override. HeroUI's packaged `useTheme` uses `THEME_STORAGE_KEY = "heroui-theme"` and is unsuitable for this existing key contract. [VERIFIED: web/src/App.tsx:82-99; web/index.html:3-14; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:132-135] `localStorage.getItem('gw_theme')`, `'(prefers-color-scheme: dark)'`, `'dark'`, `'light'`, `<head>`. [CITED: heroui.com/docs/react/getting-started/dark-mode] [CITED: tailwindcss.com/docs/dark-mode] [CITED: registry.npmjs.org/@heroui/react/-/react-3.2.9.tgz]
- Scope old custom properties to the legacy view and its own notification host. Retain the current fonts, remove old body palette/overflow utilities and global legacy border/focus/scroll styling, and give wide content a local scroll region. Legacy modal markup renders in-tree. Keep the new portaled drawer, tooltip, dialogs, and toasts outside legacy token scope. Check both themes with overlay open, including their computed inherited vars and focus appearance. Use the spec's semantic surfaces, 4px spacing, 44px touch minimum and subdued accent. [VERIFIED: web/src/index.css:1-60; web/index.html:5-14; web/src/components/ui.tsx:32-63,234-261; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:44-82,132-138] `:root`, `.dark`, `--surface`, `--border`, `--muted`, `--accent`, `overflow-x: hidden`, `:focus-visible`, `role="dialog"`, `44px`.

### Native component contracts

| Composition | Use |
|---|---|
| Sign-in and shared form | `Surface`, `Form validationBehavior="aria"`, controlled `TextField`, visible `Label`, native `Input`, linked `FieldError`. `Button type="submit"` with `isPending` plus a synchronous duplicate-submit guard. Use `onPress` for commands. [CITED: heroui.com/docs/react/components/form] [CITED: heroui.com/docs/react/components/text-field] [CITED: heroui.com/docs/react/components/button] |
| Navigation and overlays | Use `Drawer.Backdrop` with `isOpen` / `onOpenChange` and the default `variant="opaque"`, `Drawer.Content placement="left"`, a named `Drawer.Dialog` with heading/body/footer, and a labeled `Drawer.CloseTrigger`. Use Modal for task forms, AlertDialog for destructive confirmations, Dropdown for actions, and Tooltip compound parts for named icon commands. [CITED: heroui.com/docs/react/components/drawer] [CITED: heroui.com/docs/react/components/modal] [CITED: heroui.com/docs/react/components/alert-dialog] [CITED: heroui.com/docs/react/components/dropdown] [CITED: heroui.com/docs/react/components/tooltip] |
| Data and feedback | Define a shared page header and wrapping actions. Use `Table.ScrollContainer` with named `Table.Content`, `Table.Header` columns, and `Table.Body`. Use inline `Alert` or linked field error, `Chip` with text, `Spinner` / `Skeleton` with labeled busy state, and `Toast.Provider` for transient acknowledgments. Exercise loading, successful empty, filtered empty, partial, stale-refresh error, first-load error, populated, pending, and disabled states. [CITED: heroui.com/docs/react/components/table] [CITED: heroui.com/docs/react/components/alert] [CITED: heroui.com/docs/react/components/toast] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:132-138,181-185] `Initial fetch`, `Partial success`, `Refresh failure`, `First-load failure`, `Pending mutation`. |

The official docs and v3.2.9 published declarations cover component names and drawer structure. Confirm the exact installed APIs for other composed pieces after the checkpoint, including the overlay close/focus timing and emitted CSS. [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: registry.npmjs.org/@heroui/react/-/react-3.2.9.tgz]

### Session coordinator and live state

Preserve the typed client seams `let csrfToken = '';`, `credentials: 'same-origin'`, `headers['x-csrf-token'] = csrfToken`, ``fetch(`/api/admin${path}`, init)``, `if (res.status === 401 && path !== '/login')`, and `if (path !== '/session') onUnauthorized?.();`. Add a runtime success check for auth because the generic assertion `return data as T;` does not validate JSON shape. Require `ok: true` and a nonempty string token for session and login, and `ok: true` for confirmed logout. The Rust bodies contain `json!({ "ok": true, "csrf_token": csrf_token })`, `json!({ "ok": true, "csrf_token": csrf })`, and `json!({ "ok": true })`. Login is public and rate-limited. Logout is mounted outside the protected middleware and clears the cookie. Keep the existing client mutation headers and distinguish a protected data 401 from any logout outcome. [VERIFIED: web/src/lib/api.ts:291-354; src/admin/mod.rs:141-187,225-264,343-356] `.route("/login", post(handle_login))`, `.route("/logout", post(handle_logout))`, `StatusCode::UNAUTHORIZED`, `StatusCode::TOO_MANY_REQUESTS`.

| Event | State and UI |
|---|---|
| Startup/retry | Only a current valid success mounts the shell and installs the in-memory CSRF. A startup 401 shows empty sign-in. Network, server, or malformed success shows check failure and retry. On a view change following retry, focus the visible destination. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:93-100,111-112] `Checking your session...`, `Retry session check`, `GET /session`, `401`. |
| Login | Submit the unchanged password through one form handler. Block duplicate requests synchronously, and keep the field read-only while pending. Blank input focuses its field and sends no request. Login 401 clears the rejected value and focuses the invalid field. For 429 or unavailable, retain the editable value with the prescribed form-level message. On success clear it and move focus to main while retaining the hash. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:86-102,111-115] `autocomplete="current-password"`, `401`, `429`, `Signing in...`, `Incorrect admin password. Try again.` |
| Logout | Set a session-scoped pending flag immediately. On confirmed result clear CSRF, password, live rows, tick, connection state, drawer and legacy notifications. A failed response shows persistent retry feedback while retaining current auth unless a current protected fetch reports expiry. Preserve hash and theme, focus the heading on exit, and avoid duplicate announcements. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:101-115] `POST /logout`, `Signing out...`, `Signed out.`, `Couldn't sign out. Check the connection, then try again.` |
| Protected 401 or SSE disconnect | Process a 401 only from the authenticated generation that sent the request. Perform the same teardown on expiry and show the specified expiry message. Treat stream errors as connection status and let EventSource reconnect. The backend validates sessions when requests enter, and the stream subscribes after that check. Exercise expiry with a subsequent protected fetch. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:100-105,113-115; src/admin/mod.rs:267-334,343-350; src/admin/ops.rs:721-738; src/db/mod.rs:529-548] `Your session expired. Sign in again to continue.`, `Reconnecting`, `401`, `let rx = state.events_tx.subscribe();`, `if expires_at <= now_ms()`. [CITED: developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events] |

Use a current-session generation and an operation guard for setup, retry, login and logout. Capture the authenticated generation when each protected request starts. On response, scope the global unauthorized callback to the generation and registered owner that initiated the request. A late 401 must be ignored by a subsequent login. Detach handlers on StrictMode cleanup and abort startup reads where practical. Ignore stale completions before modifying CSRF or UI. Serialize credential mutations since ignoring JavaScript responses does not undo HTTP cookie effects. Use idempotent teardown and check the captured generation in stream callbacks before updating live state. [CITED: react.dev/reference/react/useEffect#fetching-data-with-effects] [VERIFIED: web/src/main.tsx:7-12; web/src/lib/api.ts:299-345; src/admin/mod.rs:225-254] `<React.StrictMode>`, `let onUnauthorized: (() => void) | null = null;`, `onUnauthorized?.()`, `res.headers_mut().insert(SET_COOKIE, val);`.

Keep the stream outside route, theme, and drawer effects. Model connection states from start, open, and error, close the instance on auth exit/unmount, and prevent its disposed callbacks from resetting a new connection. Retain named events, a 100-row cap, and the existing page props. Handle malformed event envelopes as data errors. Use one authenticated connection in steady state and check cleanup during development setup/cleanup/setup. [VERIFIED: web/src/App.tsx:132-156,394-410; src/admin/ops.rs:721-738; src/state.rs:84-117] `new EventSource('/api/admin/events', { withCredentials: true })`, `'request_log'`, `'key_status'`, `.slice(0, 100)`, `es.close()`, `liveTick={liveTick}`, `liveLogs={liveLogs} sseConnected={sseConnected}`, `.interval(Duration::from_secs(15))`, `.text("ping")`. [CITED: react.dev/reference/react/useEffect] [CITED: developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events]

### Route catalog and focus handoff

Use one typed catalog and preserve existing mount props. The table quotes IDs, labels and mount names from the current shell, with groups and canonical hashes from the approved spec. [VERIFIED: web/src/App.tsx:36-75,394-410; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:119-130]

| Group | Existing ID / label | Canonical hash | Existing mount |
|---|---|---|---|
| Monitoring | `'overview'` / `Overview` | `#/overview` | `<OverviewPage liveTick={liveTick} />` |
| Monitoring | `'analytics'` / `Analytics & Cost` | `#/analytics` | `<AnalyticsPage />` |
| Monitoring | `'logs'` / `Live Logs` | `#/logs` | `<LogsPage liveLogs={liveLogs} sseConnected={sseConnected} />` |
| Monitoring | `'health'` / `Provider Health` | `#/health` | `<HealthPage />` |
| Relay configuration | `'providers'` / `Providers` | `#/providers` | `<ProvidersPage />` |
| Relay configuration | `'keys'` / `API Keys` | `#/keys` | `<ApiKeysPage />` |
| Relay configuration | `'gateway-keys'` / `Gateway Keys` | `#/gateway-keys` | `<GatewayKeysPage />` |
| Relay configuration | `'routes'` / `Routes` | `#/routes` | `<RoutesPage />` |
| Relay configuration | `'models'` / `Models & Pricing` | `#/models` | `<ModelsPricingPage />` |
| Relay configuration | `'rules'` / `Error Rules` | `#/rules` | `<ErrorRulesPage />` |
| Administration | `'settings'` / `Settings` | `#/settings` | `<SettingsPage />` |
| Administration | `'backup'` / `Backup & Restore` | `#/backup` | `<BackupPage />` |

Use native links in nav landmarks and preserve modified clicks. Feed initial URL, hashchange and back/forward through one catalog. Accept `#id` and `#/id`, resolve unknown or empty hash to `'overview'` without URL writes, and keep hash through auth changes. An unmodified click on the already active route should preserve history and focus unless it closes the drawer. Give the active link `aria-current="page"`. Name main for the route, use `tabindex="-1"`, update the document title, and focus/reset scroll on a committed route change. Handle skip activation explicitly so focus moves without touching the hash. [VERIFIED: web/src/App.tsx:70-75,101-105,158-162,394-410; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:127-130] `replace(/^#\/?/, '')`, `'overview'`, `'hashchange'`, `id="main-content"`, `#id`, `#/id`, `aria-current="page"`, `tabindex="-1"`. [CITED: developer.mozilla.org/en-US/docs/Web/API/Window/hashchange_event]

Use the desktop sidebar from 1024px. Below that width the four quick links follow `Overview`, `Cost`, `Providers`, `Logs` and share one all-pages drawer with the `More` command and the header opener. Preserve responsive safe-area clearance, prefer actual chrome size when wrapping, and ensure hidden controls leave the accessibility tree. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:103-105,127-130; web/src/App.tsx:56-70] `1024px`, `240px`, `640px`, `288px`, `More pages`, `Open all pages`, `['overview', 'analytics', 'providers', 'logs']`.

Record the actual opener when opening the controlled drawer. Give initial focus to the close control. For Escape, backdrop, explicit close or active-route selection restore that opener. For a new route or history selection, record a pending main-focus destination and consume it after the overlay actually releases focus. Use observed exit/unmount or a supported lifecycle signal and handle both animated and reduced-motion cases. Avoid timers tied to animation duration. On resize, restore the visible desktop link or main when the opener is hidden. Cancel stale handoffs on reopen or auth exit. [CITED: heroui.com/docs/react/components/drawer] [CITED: w3.org/WAI/ARIA/apg/patterns/dialog-modal/] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:129-130] `Close all pages`, `Tab and Shift+Tab stay inside`, `after the overlay releases focus`.

## Don't Hand-Roll

| Problem | Use instead |
|---|---|
| Overlay trapping, Escape, positioning and backdrop | HeroUI's Drawer, Modal, Tooltip, Dropdown and AlertDialog. Add only application-level routing and opener focus coordination. [CITED: heroui.com/docs/react/components/drawer] [CITED: w3.org/WAI/ARIA/apg/patterns/dialog-modal/] |
| Hash history | Native anchors, browser history, and the existing parser/callback. [VERIFIED: web/src/App.tsx:72-75,101-105] `readHashView`, `'hashchange'`. [CITED: developer.mozilla.org/en-US/docs/Web/API/Window/hashchange_event] |
| Token store and reconnect loop | Existing typed client with memory-only CSRF and browser EventSource reconnect. [VERIFIED: web/src/lib/api.ts:299-319; web/src/App.tsx:132-156] `csrfToken`, `credentials: 'same-origin'`, `new EventSource('/api/admin/events', { withCredentials: true })`. [CITED: developer.mozilla.org/en-US/docs/Web/API/Server-sent_events/Using_server-sent_events] |
| Palette, spacing internals and validation text wiring | Native HeroUI tokens and parts, approved layout and copy. [CITED: heroui.com/docs/react/getting-started/design-principles] [CITED: heroui.com/docs/react/components/text-field] |

## Common Pitfalls

| Pitfall | Plan check |
|---|---|
| Root CSS wins against component defaults, or overlays render in the wrong mode | Check a semantic surface and focus ring on the shell and a portaled drawer/tooltip in both modes. Check that legacy body overflow is gone and existing modal/notify styling survives. [VERIFIED: web/src/index.css:3-60; web/src/components/ui.tsx:32-63,234-261] `:root`, `.dark`, `:focus-visible`, `overflow-x: hidden`, `aria-live="polite"`. [CITED: developer.mozilla.org/en-US/docs/Web/CSS/@layer] |
| Startup failure is mistaken for bad credentials, or stale response ends a newer session | Exercise invalid shape, startup 401, wrong password, throttled login, failed logout, and late protected 401 after a new auth generation. Assert single auth submission and absence of stale live rows and notifications. [VERIFIED: web/src/App.tsx:116-191; web/src/lib/api.ts:337-346] `.catch(() => {`, `setLoginError((err as Error).message);`, `// ignore`, `path !== '/login'`, `path !== '/session'`, `return data as T;`. [CITED: react.dev/reference/react/useEffect] |
| Drawer focus restoration races new route focus | Verify the final focused element after the overlay exit for both openers and both motion modes. Verify resize, back/forward during open, and unchanged active selection. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:127-130] `Escape, close or backdrop restores focus to that opener`, `after the overlay releases focus`. |
| Browser showing a stale bundle or an unauthenticated SSE reconnect is counted as a pass | Compare gateway-served HTML and referenced assets to the just-built files. Separate stream disconnect testing from server expiry. Confirm closure on logout and active-session expiry via a protected request. [VERIFIED: src/static_assets.rs:6-29; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:159-165] `"web/dist/"`, `"index.html"`, `SESSION_TTL_SECS`. |

## Code Examples

The CSS entry order is documented by HeroUI. Use scoped legacy rules in the application and the selector-driven dark variant for `dark:` utilities. The entry's existing Tailwind import is `@import "tailwindcss";`. [VERIFIED: web/src/index.css:1-1] [CITED: heroui.com/docs/react/getting-started/quick-start] [CITED: tailwindcss.com/docs/dark-mode]

```css
@import "tailwindcss";
@import "@heroui/styles";
@custom-variant dark (&:where(.dark, .dark *));
```

For theme, keep the bootstrap and runtime parser's valid values equivalent to the approved key/value contract. `setAttribute` and class updates act on the same root. These lines show the state application, with storage parsing, preference detection, and read/write failure handling specified above. [CITED: heroui.com/docs/react/getting-started/dark-mode] [VERIFIED: web/src/App.tsx:82-99; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:132-135] `'dark'`, `'light'`, `'gw_theme'`, `data-theme`.

```ts
function applyMode(mode: 'light' | 'dark') {
  const root = document.documentElement;
  root.classList.toggle('dark', mode === 'dark');
  root.classList.toggle('light', mode === 'light');
  root.setAttribute('data-theme', mode);
}
```

## Runtime State Inventory

The UI migration preserves persisted contracts. The table covers app state and the isolated verification fixture. Installed production instances and their external configuration were outside the research scope. [VERIFIED: .planning/REQUIREMENTS.md:55-61; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:13-15,159-165] `Backend, database, proxy, security, authentication, or API changes`, `SESSION_TTL_SECS`.

| Category | Items found | Action required |
|---|---|---|
| Stored data | `localStorage.getItem('gw_theme')`, `'dark'`, `'light'`, and server `admin_sessions`. [VERIFIED: web/src/App.tsx:82-99; src/db/mod.rs:502-548] | Preserve preference compatibility and session schema. Use a disposable SQLite DB for verification. |
| Live service config | Same-origin Rust admin routes plus build-time frontend embed. [VERIFIED: src/lib.rs:114-125; src/static_assets.rs:6-29] `.nest("/api/admin", admin_routes)`, `#[folder = "web/dist/"]`. | Keep service config and proxy contract. Point any temporary preview only to the fixture port. |
| OS-registered state | No new registrations required by phase scope. The fixture can run as a private child process. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:159-161; src/main.rs:207-231] `GATEWAY_PORT`, `TcpListener::bind(bind_addr)`. | Stop the owned process and remove the scratch DB and browser profile when done. |
| Secrets and env vars | `GATEWAY_HOST`, `GATEWAY_PORT`, `DATABASE_PATH`, `ENCRYPTION_KEY`, `ADMIN_PASSWORD_HASH`, and `SESSION_TTL_SECS`. [VERIFIED: src/config.rs:34-79,90-96] | Keep their names. Generate disposable values in the fixture. Keep secrets off test evidence. |
| Build artifacts / installed packages | Existing web bundle and the binary's assets need to match. [VERIFIED: web/vite.config.ts:22-25; Dockerfile:16-17; src/static_assets.rs:6-8] `outDir: 'dist'`, `emptyOutDir: true`, `COPY --from=web-builder /src/web/dist ./web/dist`. | Run a clean install, typecheck, and build, then rebuild the fixture binary and compare its HTTP asset bytes. |

## Environment Availability

| Dependency | Available in research workspace | Use or fallback |
|---|---|---|
| Node and npm | `v22.22.1`, `10.9.4`. [VERIFIED: node --version and npm --version] | Scratch baseline `npm ci`, typecheck and build passed. Use project web scripts. |
| Cargo, rustc, host build tools | `cargo`, `rustc`, `cc`, `gcc` and `clang` were unavailable on PATH. [VERIFIED: command -v probes] | Use a Rust-capable runner with a linker. Require the declared minimum `rust-version = "1.89"`. [VERIFIED: Cargo.toml:1-6] |
| Docker | Client `29.10.1`. Daemon probe reported `permission denied while trying to connect to the docker API at unix:///var/run/docker.sock`. [VERIFIED: docker --version and docker info] | CI or an authorized Docker host can build the current checkout's image for private verification. |
| OpenSSL, curl, Chromium | OpenSSL `3.5.5` and curl available. Cached Chrome for Testing `159.0.8154.6` ran the baseline sign-in DOM smoke. [VERIFIED: openssl version, curl --version and Chromium --version/--dump-dom] | Use a separate browser profile and DevTools for the acceptance states. |
| Cached gateway | Scratch debug binary identified as `ai-relay-gateway 1.0.0`. Direct probe reported `/readyz 200 application/json`, `/ 404 text/plain; charset=utf-8`, `/api/admin/session 401 application/json`. [VERIFIED: cached binary --version and loopback curl] | Baseline gateway for the tested proxy fallback. Use a current-source release-profile build to verify embedded asset delivery. |

### Real embedded fixture — required browser gate

Run from repository root with Rust available. Choose an unused loopback port. Keep the shell open for the browser checks and exit to clean up. The binary build below is a local test artifact, with publication governed by AGENTS.md. The config keys and CLI are `GATEWAY_HOST`, `GATEWAY_PORT`, `DATABASE_PATH`, `ENCRYPTION_KEY`, `ADMIN_PASSWORD_HASH`, `SESSION_TTL_SECS`, binary `name = "ai-relay-gateway"`, `Serve`, `HashPassword`, and `"/readyz"`. The launcher uses `web/dist/` and the fixture's own blank `.env`, since gateway startup calls `dotenvy::dotenv()`. [VERIFIED: Cargo.toml:13-15; src/main.rs:29-38,108-129,207-231; src/config.rs:34-79,90-96; src/lib.rs:118-125; src/static_assets.rs:6-29; AGENTS.md:37-40] [CITED: docs.rs/rust-embed/8.14.0/rust_embed/]

```bash
# Bash, from repository root. Choose an unused port and disable xtrace.
set +x
set -euo pipefail
repo=$PWD
(cd web && npm ci && npm run typecheck && npm run build)
cargo build --locked --release --bin ai-relay-gateway --target-dir "$repo/target"

port=${FIXTURE_PORT:-18081}
origin="http://127.0.0.1:$port"
umask 077
fixture=$(mktemp -d)
gateway_pid=''
cleanup() {
  if [[ -n "$gateway_pid" ]]; then
    kill "$gateway_pid" 2>/dev/null || true
    wait "$gateway_pid" 2>/dev/null || true
  fi
  rm -rf -- "$fixture"
}
trap cleanup EXIT
bin="$repo/target/release/ai-relay-gateway"
: > "$fixture/.env"
openssl rand -hex 16 > "$fixture/password"
hash=$("$bin" hash-password < "$fixture/password")
ttl=()
# Set FIXTURE_TTL=30 only for a separate run with a fresh DB and browser profile.
if [[ -n ${FIXTURE_TTL:-} ]]; then ttl+=("SESSION_TTL_SECS=$FIXTURE_TTL"); fi
(
  cd "$fixture"
  exec env -i PATH="$PATH" GATEWAY_HOST=127.0.0.1 GATEWAY_PORT="$port" \
    DATABASE_PATH="$fixture/gateway.db" ENCRYPTION_KEY="$(openssl rand -base64 32)" \
    ADMIN_PASSWORD_HASH="$hash" "${ttl[@]}" "$bin" serve
) > "$fixture/gateway.log" 2>&1 &
gateway_pid=$!
unset hash
for i in {1..50}; do
  kill -0 "$gateway_pid"
  if curl -fsS --max-time 1 "$origin/readyz" >/dev/null 2>&1; then break; fi
  sleep .2
done
curl -fsS --max-time 3 "$origin/readyz" >/dev/null
curl -fsS --max-time 3 "$origin/" -o "$fixture/served.html"
cmp "$fixture/served.html" "$repo/web/dist/index.html"
```

Compare at least one referenced JS and CSS asset to the corresponding freshly built file. Open the origin in a fresh browser profile and enter the disposable password from the private fixture file. Close the browser and any active streams before leaving the fixture shell. The execution gate requires the resulting browser evidence on the current implementation. [VERIFIED: src/static_assets.rs:17-44; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:159-165] `"assets/"`, `"no-store"`, `fresh browser profile`.

**Current-source fallback.** Use the CI frontend build and artifact handoff before the Rust job, or build a temporary private Docker image with `docker build --target runtime -t gateway-phase1-fixture .` on a host with daemon access. For Docker serve, publish only on host loopback, use a disposable volume and freshly generated container secrets, and use a fresh browser profile. Check the same readiness and byte identity before beginning browser acceptance. Docker stage and env anchors are `AS runtime`, `GATEWAY_HOST=0.0.0.0`, `GATEWAY_PORT=8080`, `DATABASE_PATH=/data/gateway.db`, and `VOLUME ["/data"]`. [VERIFIED: Dockerfile:1-46; .github/workflows/ci.yml:11-46]

**Tested browser development fallback.** Run the real scratch gateway on a free port with isolated secrets and DB as above. In a scratch copy of `web`, set the existing proxy targets to that port, run `npm ci`, `npm run typecheck`, and `npm run build`, then `npm run preview -- --host 127.0.0.1 --port 18082 --strictPort`. Use the preview origin so admin calls, cookies, and SSE remain same-origin in the browser. The scratch probe rewrote `'http://127.0.0.1:8080'` to `'http://127.0.0.1:18081'`, with `'/api'`, `'/v1'`, `'/healthz'`, and `'/readyz'` on the same proxy. Baseline Chromium rendered the password field, the sign-in and session probe confirmed CSRF readback, and `HTTP/1.1 200 OK`, `content-type: text/event-stream`, and `event: request_log` were observed through preview. Full new UI acceptance and embedded asset evidence still require the current-source fixture. [VERIFIED: web/vite.config.ts:13-24; web/package.json:6-11; scratch preview, loopback curl, Chromium DOM smoke] [CITED: v6.vite.dev/config/preview-options.html#preview-proxy]

### Fixture exercise and evidence

1. In the fresh no-provider fixture, create a disposable Gateway Key in the existing view. After reload, edit or delete a disposable key through the same client to exercise restored CSRF. Check header presence only. `api.post<{ key: string }>('/gateway-keys', payload)` returns the one-time key through `Json(json!({ "id": id, "key": key }))`. [VERIFIED: web/src/pages/GatewayKeysPage.tsx:74-103; src/admin/routing.rs:23-30,456-509]
2. With Live Logs and the authenticated stream open, send one normal JSON chat request with the disposable key to `/v1/chat/completions` and a synthetic model/message. Use a private header file to pass the credential if scripting and log only response status. The gateway returns `503` with no providers and still calls `state.enqueue_log(log)`, which emits `"request_log"`. This reproduced with no external upstream or paid credential. Check live logs, then repeat from Overview and verify its refresh. If the event stream is quiet, allow for the 15-second keepalive or produce one isolated relay request. [VERIFIED: tests/integration.rs:436-443; src/proxy/forward.rs:315-345; src/state.rs:102-117; src/admin/ops.rs:721-738; loopback request/stream probe] `"/v1/chat/completions"`, `log.status = 503`, `.interval(Duration::from_secs(15))`, `event: request_log`.
3. Use browser request controls to delay or interrupt a real session check, restore connectivity, and retry. Verify blank, rejected, pending, successful and reload paths, failed logout and retry, confirmed logout and focused heading. In a fresh short-TTL fixture, wait for expiry and trigger a protected fetch via the app (for example navigating to Settings). Independently interrupt streaming while session/backing gateway remain valid, then recover native reconnect. Verify one stream in steady state and teardown on exit, including a late request/SSE completion check. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:109-115,159-163; web/src/pages/SettingsPage.tsx:13-28] `SESSION_TTL_SECS`, `api.get<SettingsDTO>('/settings')`.
4. Check both modes at `320px`, `768px`, and `1440px`, and resize across `1024px`. Visit every route from desktop, drawer, and direct hash (including a signed-out deep link). Exercise all quick links, aliases, unknown fallback, browser history, current and More indications, and hash-preserving skip. For both drawer openers verify focus containment, Escape and close restoration, backdrop, route selection and resize focus, short-height scroll and reduced motion. Assess overflow and text wrap at zoom, check system defaults and persisted explicit overrides, and inspect portal tokens. [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:119-138,159-165] `320px`, `768px`, `1440px`, `1024px`, `gw_theme`.
5. Run local Chrome DevTools Lighthouse Accessibility in Snapshot mode for current sign-in, shell, and open drawer states in both themes. Manually verify announcements, keyboard order, focus, reflow, actual text/focus contrast, touch targets, and keyboard scrolling. Save redacted screenshots/audit findings and note viewport, mode, browser version, and fixture/build used. Snapshot mode preserves the active state for the audit. [CITED: developer.chrome.com/docs/devtools/lighthouse/] [CITED: developer.chrome.com/docs/lighthouse/accessibility/scoring] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:159-165] `WCAG 2.1 AA`, `redact credentials, cookies, CSRF tokens and secret-bearing payloads`.

## Security Domain

Map local enforcement to OWASP ASVS **5.0.0** chapter names. Review the frontend changes at level 1 and block on high findings per project config. Use the existing server as the authority for auth and mutations. Log any baseline deployment questions separately. [CITED: owasp.org/www-project-application-security-verification-standard/] [VERIFIED: .planning/config.json:51-53] `"security_enforcement": true`, `"security_asvs_level": 1`, `"security_block_on": "high"`.

| ASVS v5 area | Phase application and defensive verification |
|---|---|
| V1 Encoding and Sanitization / V2 Validation and Business Logic | Render runtime values as text and validate auth response shape before accepting auth. Keep server validation authoritative. [CITED: github.com/OWASP/ASVS/tree/v5.0.0/5.0/en] [VERIFIED: web/src/lib/api.ts:319-346] `JSON.parse(text)`, `return data as T;`. |
| V3 Web Frontend Security, including 3.5.1 | Retain same-origin requests, backend-bound CSRF, existing cookies, and protect credentials from evidence/logging. Stock loopback fixture is HTTP. Review 3.3.1's Secure and cookie name prefix criteria separately for deployment. Baseline cookie name and Secure behavior come from Rust. [CITED: github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x12-V3-Web-Frontend-Security.md] [VERIFIED: src/admin/mod.rs:21-21,124-134,303-329; src/config.rs:90-96] `"gw_session"`, `"; Secure"`, `HttpOnly; SameSite=Strict; Path=/api`, `.get("x-csrf-token")`, `env_bool("COOKIE_SECURE", !bind_addr.ip().is_loopback())`. |
| V6 Authentication (6.3.1), V7 Session Management (7.4.1), V8 Authorization (8.2.1) | Respect server throttling, test expired and signed-out states against protected APIs, and verify session state and SSE are torn down on exit. Sidebar state is presentation. [CITED: github.com/OWASP/ASVS/tree/v5.0.0/5.0/en] [VERIFIED: src/admin/mod.rs:141-163,236-255,267-334,343-356] `MAX_LOGIN_FAILS`, `StatusCode::TOO_MANY_REQUESTS`, `delete_admin_session`, `require_admin`. |
| V14 Data Protection (14.3.1), V16 Security Logging and Error Handling | Clear authenticated DOM and in-memory data when session terminates, and retain only mode preference across sessions. Use fixed auth messages and redact fixture evidence. Keep existing no-store response handling. [CITED: github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x23-V14-Data-Protection.md] [CITED: github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x25-V16-Security-Logging-and-Error-Handling.md] [VERIFIED: src/admin/mod.rs:336-356; AGENTS.md:33-33] `HeaderValue::from_static("no-store")`. |
| V11 Cryptography | Existing gateway boundary. Preserve password hashing and session handling, including the CLI's generation of a disposable Argon2id hash. [CITED: github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x20-V11-Cryptography.md] [VERIFIED: src/config.rs:62-76; src/main.rs:114-129] `"$argon2id$"`, `hash_password(&pw)?`. |

| Threat | STRIDE | Phase control |
|---|---|---|
| Stale response causes auth state change or leaks previous data | Spoofing / Information disclosure | Guard by session generation, close old SSE, clear protected UI, and exercise expiry/relogin. [CITED: react.dev/reference/react/useEffect#fetching-data-with-effects] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:113-115] `Do not let a late response from an old session restore its UI.` |
| Forged mutation or unintended duplicate submit | Tampering | Preserve session-bound CSRF for protected API calls and add synchronous UI single-flight guards. [CITED: github.com/OWASP/ASVS/blob/v5.0.0/5.0/en/0x12-V3-Web-Frontend-Security.md] [VERIFIED: src/admin/mod.rs:289-329] `constant_time_eq(csrf_hdr, &session.csrf_token)`. |
| Secret-bearing state in logs, toasts, or capture | Information disclosure | Use fixed reviewed copy, scope legacy host to active auth, and inspect only status and safe header names. [VERIFIED: AGENTS.md:33-33; .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:111-115,159-163] `do not echo raw API errors or credentials`, `check header presence, never its value`. |

## State of the Art

Use HeroUI v3's CSS-driven default themes and compound component APIs. The selected release pairs React Aria Components `1.23.0` with React Aria `3.54.0`. Plan composition work against that release and the installed declarations. [CITED: heroui.com/docs/react/releases/v3-2-9] [CITED: heroui.com/docs/react/migration] [CITED: heroui.com/docs/react/getting-started/dark-mode]

## Assumptions Log

| ID | Claim | Risk and resolution |
|---|---|---|
| A1 | [ASSUMED] The selected packages will integrate cleanly with the current Vite build and existing `manualChunks` after the dependency install. | Compile the exact imports, run a clean build, and open the built console in the browser before building the shell. Lock-only resolution and released declarations establish the peer and API starting point. [VERIFIED: web/vite.config.ts:22-32] `manualChunks`. |

## Open Questions (RESOLVED)

- **RESOLVED — Embedded acceptance:** Build the current checkout on a Rust-capable runner after building the frontend. Use the existing Docker runtime build on an authorized Docker host if a native runner is unavailable. Both paths require a running isolated gateway and a byte check of the served assets. Use the tested preview for development while arranging the fixture and record missing runner access as an execution blocker if neither build path is available. [VERIFIED: command -v cargo/rustc and docker info, scratch preview probe]
- **RESOLVED — Drawer focus:** Track the actual opener and let the native drawer finish releasing focus before applying the route or resize destination. Verify both openers, dismissal and route outcomes, and reduced motion against the installed drawer in browser acceptance. [CITED: heroui.com/docs/react/components/drawer] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md:129-130] `Track the actual opener (header or More).`

## Sources

- **Primary repository and direct probes.** Approved UI spec, roadmap, code and lockfile ranges above, npm strict scratch resolve, upstream byte comparison, and the isolated gateway/Chromium baseline. [VERIFIED: tool results and cited repository source ranges]
- **Official documentation.** HeroUI Quick Start, Dark Mode, first-party MCP component inventory/docs and v3.2.9 release notes. React effect semantics, MDN browser APIs, the ARIA dialog pattern, OWASP ASVS v5.0.0, and Chrome DevTools Lighthouse. [CITED: heroui.com/docs/react/getting-started/quick-start] [CITED: react.dev/reference/react/useEffect] [CITED: github.com/OWASP/ASVS/tree/v5.0.0/5.0/en] [CITED: developer.chrome.com/docs/devtools/lighthouse/]
- **Documentation lookup.** The GSD research plan selected Context7 for docs. The session used first-party HeroUI MCP and official source pages because Context7 tooling was unavailable. The confidence seam classified the selected packages LOW through the `SUS` result. [VERIFIED: gsd-tools query research-plan and classify-confidence runs, tool discovery]

## Metadata

| Area | Confidence | Reason |
|---|---|---|
| Standard stack | MEDIUM | Exact strict peer resolution and first-party package sources. The gate flagged both direct packages and installed-build verification remains pending. |
| Architecture | HIGH | Confirmed by approved spec and current code. Final overlay behavior depends on integration. |
| Pitfalls and browser fixture | MEDIUM | Source-derived state and layout cases plus verified baseline gateway with preview. Fresh embedded fixture and new UI remain execution gates. |

**Research date:** 2026-12-10. Recheck package metadata and gate before installing. [VERIFIED: registry and gate observations above]
