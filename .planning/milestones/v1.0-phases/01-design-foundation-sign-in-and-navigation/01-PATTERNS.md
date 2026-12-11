# Phase 1: Design Foundation, Sign-In and Navigation — Pattern Map

- **Mapped** 2026-12-10
- **Files classified** 13, including verification references
- **Analogs found** 12 / 13

Scope comes from the approved `01-UI-SPEC.md`, `01-RESEARCH.md`, and Roadmap plans 01-02 and 01-03. Plan 01-01 supplies `DESIGN.md` as the verified design contract. Proposed paths for shared compositions, the extracted route catalog, and browser evidence are planner choices. The 12 existing views are compatibility checkpoints for Phase 1.

## File Classification

| New or modified file | Role | Data flow | Closest tracked analog | Match quality |
|---|---|---|---|---|
| `web/package.json` | config | batch | `web/package.json:6–27` | exact |
| `web/package-lock.json` | config | batch | `web/package-lock.json:1–28` | exact |
| `web/vite.config.ts` (verify build and proxy) | config | batch, request-response | `web/vite.config.ts:1–34` | exact |
| `web/index.html` | config | transform | `web/index.html:3–15` | exact |
| `web/src/main.tsx` | provider | event-driven | `web/src/main.tsx:1–13` | exact |
| `web/src/index.css` | config | transform | `web/src/index.css:1–60` | exact |
| `web/src/components/ui.tsx` (legacy boundary) | component, provider | event-driven | `web/src/components/ui.tsx:18–69,234–261` | exact |
| `web/src/components/console-ui.tsx` (proposed) | component | transform, event-driven | `web/src/components/ui.tsx:6–8,286–304` | role-match |
| `web/src/App.tsx` | component | request-response, streaming, event-driven | `web/src/App.tsx:77–452` | exact |
| `web/src/routes.tsx` (proposed extraction) | route | transform, event-driven | `web/src/App.tsx:36–75,101–105,394–410` | role-match |
| `web/src/lib/api.ts` | service | request-response | `web/src/lib/api.ts:291–354` | exact |
| `tests/integration.rs` (reuse suite, extend for specific contract regressions if needed) | test | request-response | `tests/integration.rs:38–57,946–1030` | exact |
| `01-VERIFICATION.md` (proposed phase browser evidence) | test | request-response, streaming, event-driven | — | none |

Exact identifies the incumbent file at the same seam. Role-match identifies a reusable composition or route concern currently hosted in a broader module.

## Pattern Assignments

### `web/package.json`, `web/package-lock.json`, `web/vite.config.ts`

Keep the existing npm entry points from `web/package.json` lines 5–11.

```json
"type": "module",
"scripts": {
  "dev": "vite",
  "typecheck": "tsc --noEmit",
  "build": "vite build",
  "preview": "vite preview"
},
```

Add the approved exact matching v3 pair to the existing manifest dependencies (lines 12–19). Research recommends `3.2.9` for both and specifies a blocking package checkpoint. Use npm to regenerate the lock. The lock v3 root package mirrors the manifest under `packages[""]` (`web/package-lock.json` lines 1–27). Follow the peer-resolution, lockfile diff, `npm ci`, import, and production-build checks in `01-RESEARCH.md` under Standard Stack and Package Legitimacy Audit.

Keep the Vite plugin order, `@` alias, and same-origin development proxy from `web/vite.config.ts` lines 1–21. Check the current `dist` path and manual chunks with the new imports, using lines 22–34 as the baseline.

```ts
plugins: [react(), tailwindcss()],
resolve: {
  alias: {
    '@': path.resolve(__dirname, './src'),
  },
},
```

### `web/index.html`, `web/src/main.tsx`, `web/src/index.css`

Keep the existing viewport metadata and mount contract. The `<head>` in `web/index.html` lines 3–11 is the insertion point for a synchronous theme bootstrap. Replace the legacy body paint in line 12 with semantic root canvas utilities.

```html
<div id="root"></div>
<script type="module" src="/src/main.tsx"></script>
```

The entry already imports one stylesheet and renders the app under StrictMode (`web/src/main.tsx` lines 1–13).

```tsx
import App from './App';
import { ToastProvider } from './components/ui';
import './index.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ToastProvider>
      <App />
    </ToastProvider>
  </React.StrictMode>,
);
```

Keep StrictMode and the stylesheet entry. Place the legacy notification provider and its host inside the session-owned legacy boundary, or give that legacy host equivalent explicit scoping. New compositions use HeroUI v3's CSS-driven theme and the documented toast composition where required.

Copy the Tailwind import from `web/src/index.css` line 1 and add `@import "@heroui/styles";` immediately after it per `DESIGN.md` lines 17–30. Lines 3–31 identify the old light/dark variables, and lines 33–60 identify global border, paint, overflow, typography, and focus rules to review. For example, lines 42–47 are the current body rule.

```css
body {
  background-color: var(--bg);
  color: var(--fg);
  font-family: Inter, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  overflow-x: hidden;
}
```

Keep the existing sans and mono stacks. Move legacy variables, and legacy paint and focus where needed, under the unmigrated view scope. Use local overflow for tables and other wide regions. HeroUI body portals inherit root mode and semantic tokens from `<html>`.

### `web/src/components/ui.tsx` and proposed `web/src/components/console-ui.tsx`

Use the legacy module's typed composition and slot structure (`web/src/components/ui.tsx` lines 1–8 and 286–304). The header's API and wrapping actions are useful starting points for the new shared header.

```tsx
export function PageHeader({
  title,
  description,
  actions,
}: {
  title: string;
  description?: string;
  actions?: React.ReactNode;
}) {
```

```tsx
{actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
```

Preserve the legacy export contracts for the existing consumers. Lines 32–38 show `ToastCtx.Provider` rendering `{children}` and a sibling `role="status"` / `aria-live="polite"` host. Scope that host as well as the views. Lines 242–257 show the old modal's title, accessible name, labeled close command, and independently scrolling body. Carry these roles into the documented compound Modal or Drawer in migrated UI and delegate containment, Escape, and backdrop behavior to the library.

Use the view excerpts below to establish the API boundary for shared controls.

- **Forms** use one submit handler and keep payload coercions in the view. `web/src/pages/GatewayKeysPage.tsx` lines 76–82 use `route_id: routeId ? Number(routeId) : null` and `rpm_limit: rpmLimit.trim() ? Number(rpmLimit) : null`. Lines 88–90 consume `res.key` once for the reveal. `web/src/pages/ProvidersPage.tsx` lines 234–257 show analogous view-owned submission, parsing, and defaulting. Keep credential values inside their existing form or reveal flow.
- **Tables** preserve real headers, rows, and a local scroll region. `web/src/pages/LogsPage.tsx` lines 137–157 use `<div className="overflow-x-auto">`, `<table>`, `<thead>`, and an explicit full-width empty row (`colSpan={7}`). Use a named HeroUI table with equivalent header and empty-state structure.
- **Status and errors** use the approved shared state matrix, with text labels and persistent feedback for a failed operation or a result the operator needs. Scope transient acknowledgments to the current session. The HeroUI component inventory and version-specific composition guidance live in `01-UI-SPEC.md` lines 33–42 and `01-RESEARCH.md` under Native component contracts.

### `web/src/App.tsx`

Keep typed client imports from `@/lib/api` and the existing `@/pages` imports (lines 21–35). Use the initial auth check and single native form submission as behavior anchors. The password control in lines 217–230 carries `type="password"` and `autoComplete="current-password"`, and lines 238–240 submit through the form.

```tsx
const res = await api.post<{ ok: boolean; csrf_token: string }>('/login', { password });
setCsrfToken(res.csrf_token);
setPassword('');
setAuthState('signed-in');
```

The excerpt is from `web/src/App.tsx` lines 170–173. Check the auth response shape before committing those updates. Startup 401 enters clean sign-in. Other check failures get a retry on the same surface. On sign-in, use the approved blank guard, one pending submission, linked field error for 401, and persistent form feedback for 429 or server/connection failure. Follow the approved copy and focus transitions in `01-UI-SPEC.md` lines 109–115.

Use the sign-out client call at `web/src/App.tsx` line 183. Require a confirmed success before showing the signed-out notice. Keep a retryable error in the shell on non-auth failures. On confirmed logout or a current protected 401, clear the credential and CSRF state, dispose of the authenticated subtree and its notifications, close the drawer and stream, and focus sign-in with the appropriate notice. Carry the current hash and theme through each transition.

Copy the authenticated stream lifetime and event handling at `web/src/App.tsx` lines 132–156. The opening and cleanup are in lines 134–137 and 152–156, respectively.

```tsx
if (authState !== 'signed-in') return;
const es = new EventSource('/api/admin/events', { withCredentials: true });
es.onopen = () => setSseConnected(true);
es.onerror = () => setSseConnected(false);
```

```tsx
return () => {
  es.close();
  setSseConnected(false);
};
```

Own one stream per authenticated generation, above navigation, theme, and drawer state. Guard callbacks and cleanup by generation, accept only valid event envelopes, retain the 100-row `request_log` cap, and keep the `request_log` / `key_status` tick updates (lines 138–151). Map stream errors to connection status and let EventSource reconnect. `web/src/pages/OverviewPage.tsx` lines 62–64 refresh on `[range, liveTick]`, and `web/src/pages/LogsPage.tsx` lines 16–22 accept `liveLogs` and `sseConnected` directly.

For shell layout, `web/src/App.tsx` lines 250–299, 302–338, and 414–448 provide the skip link, desktop sidebar, mobile header, live status, and quick bar seams. Lines 340–392 show the existing drawer's link body and sign-out footer. Use one controlled HeroUI Drawer and track its actual opener. Consume a pending main-focus handoff after overlay release on a committed route change. For close, Escape, backdrop, and current-route selection, restore the opener or the visible fallback at resize. Use the dimensions, responsive slots, and focus rules in `01-UI-SPEC.md` lines 127–130.

### Proposed `web/src/routes.tsx`

Extract a single typed catalog from the `ViewId` union and metadata in `web/src/App.tsx` lines 36–70. Use the spec's group order and navigation labels, including `Overview`, `Cost`, `Providers`, and `Logs` in the quick bar. Reuse the parser and listener cleanup in lines 72–75 and 101–105.

```tsx
function readHashView(): ViewId {
  const clean = window.location.hash.replace(/^#\/?/, '') as ViewId;
  return NAV_ITEMS.some((n) => n.id === clean) ? clean : 'overview';
}
```

Generate native `href="#/…"` links from that catalog, with `aria-current="page"` on the active link. Keep both input spellings (`#id` and `#/id`), native history and modified-click behavior, and a read-only Overview fallback. Give the route-named main `tabIndex={-1}`. Commit destination title, scroll reset, and focus on route changes. Handle skip activation on `main-content` without a hash write. Use the current active link to preserve history and focus, except when it dismisses the drawer back to its opener.

Carry over each of the 12 mount arms from `web/src/App.tsx` lines 399–410, including both live-prop edges. Keep the route metadata and the page mapping exhaustive.

```tsx
{view === 'overview' && <OverviewPage liveTick={liveTick} />}
{view === 'providers' && <ProvidersPage />}
{view === 'keys' && <ApiKeysPage />}
{view === 'gateway-keys' && <GatewayKeysPage />}
{view === 'routes' && <RoutesPage />}
{view === 'models' && <ModelsPricingPage />}
{view === 'rules' && <ErrorRulesPage />}
{view === 'logs' && <LogsPage liveLogs={liveLogs} sseConnected={sseConnected} />}
{view === 'analytics' && <AnalyticsPage />}
{view === 'health' && <HealthPage />}
{view === 'settings' && <SettingsPage />}
{view === 'backup' && <BackupPage />}
```

### `web/src/lib/api.ts`

Copy the typed `ApiError.status` convention from lines 291–297, keep memory-only CSRF from lines 299–304, and keep the public `api.get/post/put/del` facade from lines 349–354. Lines 311–319 show the wire conventions that existing pages rely on.

```ts
const headers: Record<string, string> = {};
const init: RequestInit = { method, credentials: 'same-origin', headers };
if (method !== 'GET' && method !== 'HEAD') {
  headers['content-type'] = 'application/json';
  if (csrfToken) headers['x-csrf-token'] = csrfToken;
  init.body = JSON.stringify(body ?? {});
}

const res = await fetch(`/api/admin${path}`, init);
```

Use the 401 branch at lines 337–346 as the seam for session ownership. Capture the initiating generation and unauthorized-handler owner per protected request. Only a current protected-data 401 invokes the coordinator. Startup session, login, and logout outcomes belong to their operation handlers. Expose cleanup for the registered owner and dispose of startup reads where practical. At the auth boundary, require `ok === true` and a nonempty string `csrf_token` for login/session, and `ok === true` for logout. The generic `data as T` return is a type assertion. Serialize credential mutations and check operation ownership before updating UI or CSRF state.

### `tests/integration.rs` and phase browser evidence

Reuse the isolated real-router setup in `tests/integration.rs` lines 38–57. It creates a `TempDir`, initializes a SQLite pool and `AppState`, starts background services, and calls `build_router(state.clone())`. Use `TestHarness::new(false)` for tests that need no private upstream (`tests/integration.rs` lines 946–949).

```rust
assert!(set_cookie.contains("HttpOnly"));
assert!(set_cookie.contains("SameSite=Strict"));
let cookie_pair = set_cookie.split(';').next().unwrap().to_string();
```

The excerpt is from `tests/integration.rs` lines 1005–1007. Lines 965–1011 show submit, status, cookie extraction, and CSRF readback. Lines 1013–1030 check a cookie-only mutation returns `403`. Lines 1152–1163 check readiness. Assert status and header behavior without printing credential values.

For browser acceptance, follow the real embedded fixture in `01-RESEARCH.md` under Environment Availability and the acceptance matrix in `01-UI-SPEC.md` lines 159–165. Build the frontend before the Rust gateway and compare the served HTML/assets to the current build. The production boundaries are `#[folder = "web/dist/"]` (`src/static_assets.rs` lines 6–8), `.nest("/api/admin", admin_routes)` and `.fallback(serve_dashboard)` (`src/lib.rs` lines 118–125). Use a loopback gateway, a disposable SQLite DB and credentials, and a fresh profile.

In that fixture, use a disposable Gateway Key to exercise normal client mutations before and after reload, and send synthetic relay traffic to exercise real `request_log` delivery and Overview refresh. Check stream lifetime, failure and recovery separately from session expiry. Use a separate short-TTL run and trigger expiry with a protected fetch. Verify all 12 mounts via desktop, drawer, and direct hashes, plus the quick bar, history, skip focus, and both drawer openers. Record the spec's viewport and theme matrix, automated accessibility results, manual keyboard and reflow observations, and redacted evidence. Use the Rust suite as a complementary HTTP regression check and capture browser results in the phase verification artifact.

## Shared Patterns

### Session and response ownership

Apply to `web/src/App.tsx`, `web/src/lib/api.ts`, and verification. `src/admin/mod.rs` lines 225–265 issue the auth JSON and cookie responses. Lines 267–334 enforce cookie/session and mutation CSRF, and lines 343–357 keep login/logout public while protecting session, data, and stream routes.

```rust
let protected = Router::new()
    .route("/session", get(handle_session))
    .merge(providers::router())
    .merge(routing::router())
    .merge(prices::router())
    .merge(ops::router())
    .route_layer(middleware::from_fn_with_state(state.clone(), require_admin));
```

Use `ApiError.status` and the approved operator copy for error presentation. Login 401 and 429 are distinct server outcomes (`src/admin/mod.rs` lines 141–187). Keep session values out of storage and evidence. The SSE server serializes `ev.kind` and the envelope and sends its 15-second keepalive (`src/admin/ops.rs` lines 721–738). Verify expiry through a subsequent protected request and use stream errors to indicate reconnecting.

### Root mode and legacy ownership

Apply to `web/index.html`, `web/src/index.css`, `web/src/main.tsx`, and both migrated and legacy UI. `web/src/App.tsx` lines 82–86 and 96–99 contain the existing preference key and root class pattern.

```tsx
const saved = localStorage.getItem('gw_theme');
if (saved) return saved === 'dark';
return window.matchMedia('(prefers-color-scheme: dark)').matches;
```

Preserve the key and accepted `light` / `dark` values. Resolve the mode before paint, fall back to system when the value is missing or invalid, and let explicit switches work in memory if storage fails. Hydrate one controller from `<html>` and set its selected mode class and `data-theme` together. Persist explicit selections and let the same root selector drive legacy `dark:` utilities, with HeroUI's default semantic tokens inherited by portals.

## No Analog Found

| File or pattern | Role | Data flow | Planning source |
|---|---|---|---|
| Proposed `01-VERIFICATION.md` browser evidence | test | request-response, streaming, event-driven | The tracked suite is Rust router integration. Use the approved browser matrix and embedded fixture for keyboard, focus, responsive, theme, and real stream evidence. |
| HeroUI v3 compound parts and post-drawer focus release | Within the shared components and shell above | event-driven | The tracked components are legacy. Verify installed v3 exports after package resolution and use the approved spec and research for composition and focus timing. |

## Metadata

- Search scope covered 27 tracked candidate paths under `web/src`, web entry/build configuration, `tests`, and targeted Rust admin and asset sources. A tracked filename check covered browser harnesses repository-wide.
- `git ls-files -- <path>` verified every named source analog. The quoted excerpts describe the current tree. Migration behavior follows the approved spec and research.
- Pattern extraction date is 2026-12-10.
