---
phase: "1"
slug: "design-foundation-sign-in-and-navigation"
status: approved
reviewed_at: "2026-12-10T14:06:11Z"
shadcn_initialized: false
preset: none
created: "2026-12-10"
---

# Phase 1: UI Design Contract

**Required reading:** Read the repository-root [DESIGN.md](../../../../DESIGN.md) before planning or implementing any console UI, including in Phases 2 and 3. It is the vendored HeroUI v3 default-theme guide. Read the accepted phase UI spec before code, and use the version-matched HeroUI docs and installed theme CSS as the source of truth for APIs and tokens.

**Scope:** Phase 1 delivers shared compositions, sign-in, and the authenticated shell; it still mounts the same 12 legacy views with the same props, queries, and workflows. Do not migrate individual views, change Rust-auth/API/SSE contracts, add product routes or features, or retire styles and controls that still have consumers. Sources: [REQUIREMENTS.md](../../v1.0-REQUIREMENTS.md) DESIGN-01 through DESIGN-03 and SHELL-01 through SHELL-03, [ROADMAP.md](../../../ROADMAP.md), [STATE.md](../../../STATE.md), and [PROJECT.md](../../../PROJECT.md). No phase context, research, or sketch decisions exist; the specific dimensions, grouping, and wording below are design defaults.

## Design System

| Property | Value |
|----------|-------|
| Tool | HeroUI v3, native React components with Tailwind CSS v4. The shadcn initialization gate is inapplicable: the project explicitly requires HeroUI, and no `components.json` was found. |
| Preset | Built-in HeroUI light and dark; no custom preset, palette, or component fork. |
| Component library | `@heroui/react` and `@heroui/styles` on the existing React 19, TypeScript, Vite and npm stack. Import HeroUI CSS after Tailwind in the CSS entry loaded by [main.tsx](../../../../web/src/main.tsx); no v2 provider. Plan 01-02 must resolve compatible stable v3 packages and peers and verify the npm lockfile before composing controls. |
| Icon library | Existing `lucide-react`. Use Lucide for shell actions and statuses; hide decorative icons from assistive technology. Use the existing gateway mark rather than new imagery or decoration. |
| Font | Keep the existing Inter/system sans stack and JetBrains Mono/system mono fallback from [index.css](../../../../web/src/index.css), with no new font download. |

## Component Inventory

Could not enumerate: on 2026-12-10 the target `@heroui/react` and `@heroui/styles` packages were neither installed nor resolved in `web/package-lock.json`; the only local UI primitives are legacy application code.

From `web/`, `node -p "Object.keys(require('@heroui/react/package.json').exports || {}).length"` and `node -p "require('@heroui/react/package.json').version"` both returned `MODULE_NOT_FOUND`. `node -p "Object.keys(require('./package-lock.json').packages).filter(p => p.endsWith('node_modules/@heroui/react') || p.endsWith('node_modules/@heroui/styles'))"` returned `[]`. Filesystem cross-check from repo root: `ls -ld web/node_modules/@heroui/{react,styles}` found neither package; `find web/src/components -maxdepth 2 -type f -name '*.tsx'` found only local `ui.tsx`.

The following are **documented targets**, not installed exports or a closed allowlist. Provenance: HeroUI React skill and first-party HeroUI React MCP `get_docs` ([Quick Start](https://heroui.com/docs/react/getting-started/quick-start), [Dark Mode](https://heroui.com/docs/react/getting-started/dark-mode), [Design Principles](https://heroui.com/docs/react/getting-started/design-principles)), then `list_components`, then `get_component_docs` for the compositions below, checked 2026-12-10. Recheck chosen compound parts, version and exports against the installed package after Plan 01-02 resolves it; check the same version's docs for any additional component.

| Documented target | Import path | Use |
|-------------------|-------------|-----|
| [Button](https://heroui.com/docs/react/components/button), [Tooltip](https://heroui.com/docs/react/components/tooltip) | `@heroui/react` | Buttons for commands: primary for sign-in, secondary for alternatives, ghost for toolbar icons, danger for destructive confirmation only. Retain native submit semantics and use documented press handling for other actions. Icon-only commands have names and tooltips shown on hover and focus. |
| [Form](https://heroui.com/docs/react/components/form), [TextField](https://heroui.com/docs/react/components/text-field), [Input](https://heroui.com/docs/react/components/input), [Label](https://heroui.com/docs/react/components/label), [FieldError](https://heroui.com/docs/react/components/field-error) | `@heroui/react` | Password form and shared field anatomy. Use a visible label, native focusable input, linked validation text, and one submission path. |
| [Surface](https://heroui.com/docs/react/components/surface), [Table](https://heroui.com/docs/react/components/table) | `@heroui/react` | Sign-in surface and shared data layout. Use a named table with headers, a local scroll container, and a real empty state, not a grid of unlabeled divs. |
| [Drawer](https://heroui.com/docs/react/components/drawer), [Modal](https://heroui.com/docs/react/components/modal), [AlertDialog](https://heroui.com/docs/react/components/alert-dialog), [Dropdown](https://heroui.com/docs/react/components/dropdown) | `@heroui/react` | Left Drawer for all pages; Modal for task forms and details; AlertDialog for future destructive confirmations; Dropdown for action menus, not page navigation. Keep documented focus and dismissal semantics. |
| [Alert](https://heroui.com/docs/react/components/alert), [Chip](https://heroui.com/docs/react/components/chip), [Toast](https://heroui.com/docs/react/components/toast), [Spinner](https://heroui.com/docs/react/components/spinner), [Skeleton](https://heroui.com/docs/react/components/skeleton) | `@heroui/react` | Persistent inline feedback, text status, transient acknowledgments, and labeled busy states. Toast never replaces an error or a result the operator needs to read. |
| [Select](https://heroui.com/docs/react/components/select), [Switch](https://heroui.com/docs/react/components/switch), [Checkbox](https://heroui.com/docs/react/components/checkbox), [NumberField](https://heroui.com/docs/react/components/number-field), [Disclosure](https://heroui.com/docs/react/components/disclosure) | `@heroui/react` | Shared field choices for later migration: options, reversible binary settings, selection, validated numbers and advanced groups. Preserve existing defaults, clear/empty values, bounds, and units; do not force a control that changes payload semantics. |

## Spacing Scale

Use the [DESIGN.md](../../../../DESIGN.md) 4px base. Author layout gaps and padding on this scale; retain HeroUI internal component spacing.

| Token | Value | Usage |
|-------|-------|-------|
| xs | 4px | Icon-to-label in quick links, label-to-hint |
| sm | 8px | Field internals, toolbar gaps, compact nav groups |
| md | 16px | Phone gutters, action groups, gaps between fields |
| lg | 24px | Tablet gutters, sign-in panel padding, drawer sections |
| xl | 32px | Desktop gutters and separation between major sections |
| 2xl | 48px | Minimum block size of quick links; not a minimum gutter |
| 3xl | 64px | Large breaks and baseline mobile chrome block size before safe-area padding |

Exceptions: 44px minimum touch target in each dimension for shell controls and navigation links on touch layouts (still on the 4px grid); device safe-area insets add only the clearance required by the hardware. Borders and native focus offsets are component tokens, not layout spacing.

## Typography

| Role | Size | Weight | Line Height |
|------|------|--------|-------------|
| Body and form input | 16px | 400 | 1.5 |
| Label, navigation, support text and dense data | 14px | 400; 600 for field labels and current nav | 1.5 |
| Section heading | 20px | 600 | 1.2 |
| Page or sign-in heading | 24px | 600 | 1.2 |

Use rem equivalents, sentence case except established names and acronyms, normal letter spacing, tabular figures for quantities, and mono for technical values. No viewport-scaled type. Preserve native component internals; the scale governs authored Phase 1 text and later migrated compositions, not legacy content in Phase 1.

## Color

Use the default HeroUI light and dark semantic pairs, not copied raw values. The 60/30/10 split describes relative visual emphasis, not a pixel quota; the shell may use less than 10% accent.

| Role | Value | Usage |
|------|-------|-------|
| Dominant (60%) | `background` / `foreground` | Root canvas and working content; dominant reading surface. |
| Secondary (30%) | `surface` / `surface-foreground`, `surface-secondary`, `overlay` / `overlay-foreground` | Sign-in panel, sidebar, mobile bars, neutral selection, and floating content; pair fields with native `field` roles. Use `separator` and `border` sparingly. |
| Accent (10%) | `accent` / `accent-foreground`, derived `focus` | Sign-in or session-retry primary button (one at a time), current-route marker, and visible keyboard focus. |
| Destructive | `danger` / `danger-foreground` | Future destructive confirmation buttons; danger also signals actual errors and invalid fields, never ordinary sign-out or a transient disconnect. |

Accent reserved for: `Sign in to console` or `Retry session check`, the current-route marker (including the More indicator for non-quick routes), and the keyboard focus indicator. Use success for `Live`, warning for `Reconnecting`, and a neutral `Connecting to live updates...` status. Status and active route are never color-only. Retain HeroUI radius and elevation, including native field radius and overlay shadow, with no extra shadows, gradients, blur, or nested cards. Verify WCAG 2.1 AA contrast on actual rendered pairs, including muted labels and focus. If an allowed default emphasis pair misses contrast, use another documented semantic variant or pair for that composition instead of changing global tokens.

## Copywriting Contract

| Element | Copy |
|---------|------|
| Sign-in heading / context | `AI Relay Gateway` / `Admin console` |
| Password label | `Admin password` |
| Primary CTA | `Sign in to console` |
| Empty state heading | `AI Relay Gateway` (signed-out form with no session, not an error) |
| Empty state body | `Enter your admin password to sign in.` Use as field guidance, not a placeholder in place of the label. The shell has no empty navigation collection. |
| Session check | `Checking your session...` |
| Error state: session check unavailable | `Couldn't check your session. Check that the gateway is running, then retry.` Action: `Retry session check`. |
| Validation: missing password | `Enter your admin password.` |
| Pending sign-in | `Signing in...` |
| Error state: rejected password | `Incorrect admin password. Try again.` |
| Error state: sign-in limited | `Too many sign-in attempts. Wait a moment, then try again.` |
| Error state: sign-in unavailable | `Couldn't sign in. Check that the gateway is running, then try again.` |
| Session expired | `Your session expired. Sign in again to continue.` |
| Sign-out command / pending / success | `Sign out` / `Signing out...` / `Signed out.` |
| Error state: sign-out unavailable | `Couldn't sign out. Check the connection, then try again.` |
| Shell navigation controls | `Skip to main content`; `Open all pages` (header icon); `More pages` (accessible name for quick-bar `More`); `All pages` (drawer heading); `Close all pages`. |
| Theme action and tooltip | `Switch to dark mode` in light; `Switch to light mode` in dark. |
| Live connection | `Connecting to live updates...` / `Live` / `Reconnecting`. |
| Shared data empty state (example for later Logs migration, not a Phase 1 page change) | `No requests in this time range` / `Send a request through the gateway, then refresh the logs.` For a filtered empty result use `No requests match these filters` / `Change or clear the filters to see more requests.` |
| Destructive confirmation | None in Phase 1. `Sign out` ends the current session without deleting data; no confirmation. For later phases specify the resource, effect and a verb-object confirmation and cancellation for each destructive action before code. |

## Sign-In and Session

- **Visual hierarchy.** One centered, max-width 384px Surface on the quiet canvas, with 16px minimum viewport gutters and 24px panel padding. Brand and theme command at the top, then a single-column labeled password form and full-width primary action as the focal point. Keep status and error text in flow so it wraps rather than clipping or covering controls. Let short viewports and the software keyboard scroll the surface into reach. Checking and check failure use the same layout without showing the credential form or shell prematurely.
- **Check versus sign-in.** Reuse [App.tsx](../../../../web/src/App.tsx) and the typed [api.ts](../../../../web/src/lib/api.ts) client. `GET /session` with valid success/auth data restores the shell and in-memory CSRF; a startup 401 shows a clean, empty sign-in form. Network, server or malformed success responses show the session-check error and retry, not an invalid-password/expired state. Display a labeled busy state during the check; no authenticated data requests or stream until auth is confirmed. On retry, keep the busy control stable and prevent duplicates. Keep focus on the retry control if it fails again; if the view changes after retry, focus the sign-in heading or authenticated main as appropriate.
- **Credential entry.** One native password field (`autocomplete="current-password"`), accepting paste/password managers, with no trimming or new password policy. Use HeroUI's ARIA validation with an explicit blank-submit guard, linked `FieldError` and focus on the field; no browser bubble or request for a blank password. Enter and pointer submit via the same handler. During `POST /login` keep the field read-only and submit pending/non-activatable without shifting the layout; guard against repeated Enter or presses. Login 401 marks only the field invalid, clears the rejected value and returns focus for retry. A 429 or connection/server failure is a persistent form-level error, not field validation; keep the editable value for retry and clear stale errors when editing or retrying. Clear the password on successful authentication and on leaving the form. Use linked error text and announce a failure once; do not echo raw API errors or credentials.
- **Exit and expiry.** `POST /logout` uses the existing client. Show `Signing out...` with one request in flight. On confirmed success clear password, in-memory CSRF and session-scoped live state, close the drawer and stream, and show the signed-out notice without altering the hash or theme. A non-auth failure keeps the shell, shows a persistent retryable sign-out error near the command, and does not claim success. After a protected API 401 during an active session, clear authenticated UI/state and move focus into sign-in with the expiry notice; do not reuse invalid-password copy. Preserve the target hash in every auth transition. Focus the new sign-in heading on exit/expiry without auto-opening the touch keyboard; focus the destination main on successful sign-in. Do not let a late response from an old session restore its UI.
- **Data boundary.** Preserve relative `/api/admin` endpoints, same-origin cookies, `x-csrf-token` for client mutations and the existing distinction between `/login`, `/session` and protected 401 handling. Never persist CSRF, store or expose passwords, or change the cookie/security contract. Preserve the single authenticated `EventSource('/api/admin/events', { withCredentials: true })`, existing named `request_log` and `key_status` handlers, 100-row bound, `liveTick`, and the Logs/Overview props. It persists across route/theme/drawer changes and closes on exit or unmount. Connection errors change live status and allow native reconnect; they are not proof of expiry. On an open stream, observe expiry when a subsequent protected request is rejected; no new session polling or server timer.

## Navigation and Responsive Layout

Use one route catalog for desktop and the mobile all-pages drawer. Keep the exact IDs/labels from [App.tsx](../../../../web/src/App.tsx); grouping is a Phase 1 default. Use the groups and link order below in both presentations.

| Group | Page and canonical hash |
|-------|-------------------------|
| Monitoring | Overview `#/overview`; Analytics & Cost `#/analytics`; Live Logs `#/logs`; Provider Health `#/health` |
| Relay configuration | Providers `#/providers`; API Keys `#/keys`; Gateway Keys `#/gateway-keys`; Routes `#/routes`; Models & Pricing `#/models`; Error Rules `#/rules` |
| Administration | Settings `#/settings`; Backup & Restore `#/backup` |

- **Desktop (1024px and up):** 240px sidebar with brand and theme command, grouped nav in a vertically scrollable middle region, and live status and sign-out at the bottom. Keep the current view's content area as the main focal point, not a branded hero. Page content uses a flexible `min-width: 0` column, 32px gutters and a 1280px maximum content container. The sidebar and main remain operable at short heights.
- **Phone and tablet (below 1024px):** Opaque sticky header with brand, live status, theme command, and an all-pages trigger. Fixed bottom quick bar uses five equal slots: Overview, Cost, Providers, Logs, More. The first four link to Overview, Analytics & Cost, Providers and Live Logs with full page names available to assistive technology and the visible short labels included in their accessible names. More opens the same Drawer as the header trigger, contains all 12 links and a sign-out footer, and is marked when the current route is outside the quick set (no `aria-current` on a command). Use 16px gutters on phone and 24px from 640px. Reserve actual header/footer and safe-area clearance so final rows and focus rings are never hidden. Let text wrap and layout reflow at zoom; never reduce type to squeeze names into controls. Use a fixed drawer width of 288px capped by viewport width minus 16px, safe areas as needed, and a vertical scroll body independent of the background.
- **Links, history and focus:** Use native `<nav>` landmarks and real `<a href="#/...">` links, not tabs, menuitems or buttons. Give the current link `aria-current="page"`, a neutral selected surface, semibold text and a visible rail; let normal keyboard and modified-click link behavior work. Resolve hash changes and back/forward through the same catalog, preserve legacy `#id` URLs as well as `#/id`, and render Overview on missing/unknown hash without adding history. A committed route change resets the main scroll without forced smooth motion and focuses the newly rendered main landmark, named for the destination; update the document title. Do not create duplicate history or steal focus on an unchanged active link. The first authenticated Tab stop is `Skip to main content`: activate it to focus the `tabindex="-1"` main target without changing the route hash or adding history.
- **Drawer and overlays:** Use a controlled left HeroUI Drawer with a named dialog, plain dim backdrop and native dialog focus containment. Track the actual opener (header or More). Start focus on `Close all pages`; Tab and Shift+Tab stay inside. Escape, close or backdrop restores focus to that opener; a new route selection or history change dismisses and hands focus to main after the overlay releases focus. Selecting the already active route dismisses back to the opener. Dismiss on switching to desktop; if the opener is hidden, focus the corresponding desktop link or main. Never leave two responsive copies of the same controls focusable outside an open dialog. Honor reduced motion and use native visible focus states; ensure fallback focus lands on a visible heading or control if the previous trigger unmounted.

## Theme, Legacy Styling and Shared States

- **One theme owner.** Read valid `gw_theme` (`light` or `dark`); with no valid value, take `prefers-color-scheme` on first load. Preserve explicit selection across auth transitions and reloads. Apply the resolved mode before first UI paint on `<html>` and keep the legacy `.dark` selector in sync with `data-theme` if both are used. If storage is unavailable, switching still works in memory. Root canvas is semantic; body portals, including drawer, tooltips, selects, dialogs and toasts, inherit the same mode. The icon-only theme command keeps focus when switched and uses the named action from the copy table.
- **Keep styles local.** [index.css](../../../../web/src/index.css) currently defines overlapping root `--surface`, `--border`, `--muted`, `--accent`, and status tokens, plus global paint, focus and overflow. Remove legacy ownership of those globals (including body utility classes in [web/index.html](../../../../web/index.html)); scope old declarations and selectors under the unmigrated view boundary, with only legacy-owned overlay/notification hosts given an equivalent explicit scope if needed. Keep new body-portaled HeroUI content outside that scope. Keep legacy `dark:` utilities controlled by the selected mode, not a second independent system setting. Retain legacy exports and consumers in [ui.tsx](https://github.com/khushveer007/ai-relay-gateway-rust/blob/5d027d9/web/src/components/ui.tsx) as a migration boundary; don't silently swap the legacy `Modal`, form fields, or `ToastProvider` under live views. Add HeroUI compositions separately for migrated surfaces. No global `overflow-x: hidden` to hide layout defects.
- **Shared layouts.** Migrated pages use one visible h1, wrapping toolbar with one primary action, flat sections and aligned data. Normal text wraps; long IDs/URLs wrap where usable, or expose the complete value with a keyboard-accessible detail/copy control if truncated. Tables and code that need horizontal width scroll within a bounded, named region reachable by keyboard; keep headers, row names and actions identifiable. Overlay body scrolls within available viewport; heading and essential dismissal/actions remain reachable. Decorative icons have no duplicate names; tooltip is not the only accessible label.
- **Shared state order.** Initial fetch: keep headings and column geometry, show labeled busy status/Skeleton, and never report empty while loading. Success: show real counts including zero; render empty only after a successful zero-row response, distinguishing no records from no filter matches. Partial success: keep good data; identify an unavailable field or failed section without treating missing as zero. Refresh failure: retain last successful data with an inline stale indication and scoped retry. First-load failure: show inline problem and retry instead of a blank or fabricated table. Pending mutation: keep controls stable, block repeated/conflicting actions, announce outcome, retain non-secret edits after failure and focus the first invalid field when applicable. Disabled controls use native state and explain an unavailable prerequisite nearby when it isn't obvious.
- **Overlay and feedback defaults.** Use Modal for forms/details; make actions specific, choose a safe initial focus for confirmations, and return focus to the opener or the next meaningful control if a row was removed. Destructive confirmations name the target and effect, disable backdrop dismissal, expose an explicit safe exit, and only close as success after confirmation by the gateway. Use inline errors for auth, fields and failed mutations, and polite status for loading/success/live transitions; do not double-announce via toast. These are foundation patterns, not a Phase 1 retrofit of existing legacy dialogs.

## Per-View Contract Checklist for Phases 2 and 3

Before each view changes, run its phase UI workflow and verify its contract. For each row, specify the screen's focal point, data/actions and placement across breakpoints; exact labels and state copy; form defaults, units, validation and payload mapping where applicable; table/chart/detail accessibility and overflow; focus and dismissal; real local gateway evidence for success, failure and cancellation where applicable. The list below is a parity checklist, not a view design or implementation assignment for Phase 1.

| Phase / view | Verify the later contract covers |
|--------------|---------------------------------|
| 2 / Providers | Create/edit/enable/disable/delete; wire formats, mapping, limits, advanced settings and initial keys; connection, discovery and balance feedback; confirmation and readback. |
| 2 / API Keys | Provider/status filters; bulk-add with duplicate results; nullable limits and key edits; activation, test, balance, recheck and deletion; hints/runtime state without stored secrets. |
| 2 / Gateway Keys | Route binding, nullable limits, create/edit/disable/revoke; one-time secret reveal and copy, prefix/last use and all existing client setup examples. |
| 2 / Routes | Model patterns, position, default-route restrictions and precedence; keyboard add, reorder and remove in the provider chain; save and readback. |
| 2 / Models & Pricing | Search and availability/mapping; price matches and candidates; catalog/override/effective rates, base and long-context tiers, sync choices and USD-per-million-token overrides. |
| 2 / Error Rules | Explicit versus inherited drop-list rules, global/provider scope, rule CRUD and activation, classification inputs and results. |
| 3 / Overview | Existing time ranges, traffic/failover/errors, latency, cost, model/provider summaries, health notices, key pools and live refresh. |
| 3 / Analytics & Cost | Time ranges, spend/savings/projections, latency/TTFB, tokens, breakdowns and failures; retain Recharts with semantic, non-color-only distinctions and keyboard/screen-reader values in both themes. |
| 3 / Live Logs | Live/reconnecting, pause/resume, refresh, filters, cursor and request-ID deduplication; attempt order, provider/key hints, models, status, errors, timings, usage and price provenance. |
| 3 / Provider Health | Gateway/provider health, key counts, circuit status, probe and reset with real result and error feedback. |
| 3 / Settings | Runtime bounds/units and readback, config version and existing security/admin audit history. |
| 3 / Backup & Restore | SQLite download, encrypted config export, keyboard file selection, JSON parse/server errors, explicit restore and cancellation, maintenance progress and report. |

## Browser Acceptance

- **Fixture:** Build the frontend (`npm run typecheck` and `npm run build` in `web/`) before building the local Rust binary with current embedded assets. Run the gateway on loopback with an unused `GATEWAY_PORT`, temporary `DATABASE_PATH`, disposable `ENCRYPTION_KEY` and `ADMIN_PASSWORD_HASH` and a fresh browser profile. Use real same-origin admin endpoints/events; don't touch a development or production database or use mocked auth/data for acceptance. Use `SESSION_TTL_SECS` only in a separate short-session run. Record browser, viewport, mode and outcomes; redact credentials, cookies, CSRF tokens and secret-bearing payloads.
- **Session states:** On a clean profile, with the real response delayed, see checking without a form/shell flash, then the signed-out form with no expiry alert. Interrupt the session check and recover via retry against the gateway; verify it isn't a password error. Check blank submit (no POST), wrong password (login 401), visible pending with a single request and no duplicate Enter/click, keyboard and pointer success, reload restoration of the same route and sign-out followed by a signed-out reload. In the short-session run, let the real session expire, then trigger a protected fetch from the shell; observe the protected 401, expiry notice, focus and stream teardown without losing the hash. Also test a transient SSE disconnect separately; it must not sign the operator out.
- **API and events:** Use a reversible admin mutation or temporary record in the isolated fixture after sign-in and after reload to confirm in-memory CSRF restoration through the normal client (check header presence, never its value). Observe one authenticated stream while signed in, none created while checking/signed out, no duplicate subscriptions after navigation/theme changes, and closure on exit/expiry. Cause real disposable relay traffic and verify a `request_log` reaches Live Logs and Overview refresh behavior is intact; observe reconnect to the actual gateway after brief stream interruption. Check no data or status from the previous session survives into a new session.
- **Navigation and presentation:** At 320px phone, 768px tablet and 1440px desktop in both modes, check sign-in, shell and drawer (where applicable); also check the 1024px mode transition, short-height scrolling, reduced motion and reflow at browser zoom. Visit all 12 via desktop, mobile `All pages`, and direct hashes at least once per navigation path, including a signed-out deep link followed by sign-in. Exercise all four quick links, current/More indication, unknown hash fallback, back/forward and hash-preserving skip link. Test keyboard focus order, focus visibility, dialog trapping/restoration from both openers, Escape, selection and resize. Verify the shell does not introduce page-level overflow or hide main controls behind fixed chrome, with local overflow and long labels still readable. Do not treat unchanged legacy visuals as fully migrated.
- **Theme and accessibility:** Test clean profiles with both system preferences; switch while signed out and signed in, reload and check `gw_theme` and visible root mode. Inspect portaled drawer/tooltip and representative shared overlay/form feedback in both modes for default semantic styles and verify no legacy token leakage. Run automated WCAG 2.1 AA checks on sign-in and shell incl. open drawer; manually check names, announcements, contrast, focus order/visibility, touch targets and keyboard scrolling. Capture redacted light/dark evidence for the shell and the sign-in states. Full legacy-view redesign and release packaging evidence belong to later phases.

## UI Considerations

The post-review probe classified 13 surfaces and 55 applicable state considerations; the element kinds were confirmed and corrected before resolution. The following concrete truths resolve those considerations. Copy referenced here is specified in the Copywriting Contract; shared composition criteria also apply to the later per-view contracts.

| Element | Categories | Acceptance truth |
|---------|------------|------------------|
| Session check | loading, error, overflow, long-text | While checking, show the labeled busy state without the form or shell; on failure show the session-check error and a stable retry. Status and error text wraps in flow and remains reachable at narrow widths and zoom. |
| Password form | empty, loading, error, partial, long-text | An empty password gets linked validation without a request. During submission, the field and action remain stable and only one request is sent. Rejection, rate limiting, and connection failure use their specified distinct feedback; preserve an editable value where specified, allow long passwords without truncating submitted content, and wrap guidance and errors. |
| Desktop navigation | loading, error, overflow, long-text | Once the session is confirmed the local catalog renders all 12 links without a separate navigation fetch; session failures use the session-check state. Groups scroll vertically at short heights, and long labels remain readable and focusable. |
| Mobile quick navigation | loading, error, overflow, long-text | The local quick links render with the authenticated shell without a separate navigation fetch; session failures use the session-check state. Five fixed slots retain readable labels, visible focus, and usable targets at narrow widths and zoom without covering content. |
| All-pages drawer | loading, error, overflow, long-text | The local route catalog is available when the authenticated drawer opens without a separate navigation fetch; session failures use the session-check state. All links and the close and sign-out controls stay reachable in a vertically scrollable dialog, with labels wrapping and focus contained and restored as specified. |
| Theme command | loading, error, long-text | Theme switching remains immediately usable in memory when storage is unavailable, keeps focus, and has an accessible action name and tooltip in either mode; no separate theme request or loading state is required. |
| Sign-out | loading, error, long-text | While signing out, indicate pending and prevent repeated requests. A failure keeps the shell available with persistent retryable feedback; the command and feedback remain readable at narrow widths and zoom. |
| Live status | overflow, long-text | Connecting, live, and reconnecting statuses are readable and distinguishable without color; they wrap or reflow without obscuring adjacent controls. |
| Brand mark | empty, loading, error, populated | The existing mark and textual gateway name are present in the normal shell and sign-in layouts. The gateway name remains visible if the mark is unavailable or fails to load, and the mark does not block authentication or navigation. |
| Shared data | empty, loading, error, populated, partial, overflow, zero-one-many | Preserve table geometry during loading; show empty only after successful zero results and distinguish filtering from no records. Show one or many real rows, retain successful data with stale feedback on refresh failure, identify partial data, and make wide content locally keyboard-scrollable. |
| Shared forms | empty, loading, error, partial, long-text | Show labeled empty fields with their actual defaults, preserve null and zero semantics, block duplicate pending actions, display field and server errors, retain non-secret edits after failure, and keep long input, labels, and guidance usable. |
| Shared overlays | empty, loading, error, partial, overflow, long-text | Empty or partially filled forms remain editable and labeled; pending and failure states are visible without losing non-secret input. Long content wraps or scrolls within the viewport while essential actions and dismissal stay reachable. |
| Shared page content | loading, error, overflow, long-text | Retain headings and geometry during loading, show scoped retry on failure, wrap toolbars and normal text, and expose complete long technical values or a keyboard-accessible detail/copy action; wide data scrolls locally. |

## Registry Safety

| Registry | Blocks Used | Safety Gate |
|----------|-------------|-------------|
| None | None; first-party HeroUI npm packages and docs only | Not applicable; no shadcn or third-party registry blocks |

## Checker Sign-Off

- [x] Dimension 1 Copywriting: PASS
- [x] Dimension 2 Visuals: PASS
- [x] Dimension 3 Color: PASS
- [x] Dimension 4 Typography: PASS
- [x] Dimension 5 Spacing: PASS
- [x] Dimension 6 Registry Safety: PASS
- [x] Dimension 7 Inventory Provenance: FLAG - target packages are not yet installed or locked; inventory is explicitly non-exhaustive. Verify exports and version-matched documentation in Plan 01-02.

**Approval:** approved 2026-12-10
