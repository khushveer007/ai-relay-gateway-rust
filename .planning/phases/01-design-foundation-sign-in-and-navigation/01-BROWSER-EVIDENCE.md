# Phase 01 Embedded Gateway Browser Evidence

## Fixture and build identity

- Gateway images: private runtime on `http://127.0.0.1:18081` and final local Rust build with `rust-embed/debug-embed` on `http://127.0.0.1:18084`. The final image served `index-B9VA5TWi.js` and `index-DJUbwdCK.css`, with byte equality for HTML and every referenced asset against its frontend build stage.
- Browser: headless Chrome `158.0.0.0`, Incognito profile.
- Viewports: 320×720, 768×800, 1024×800, 1280×800 and 1440×800 CSS pixels. The browser automation API exposes viewport sizing. Browser zoom still requires a manual check.
- The disposable database is a temporary Docker volume. The image and volume are not published.
- The exact served HTML, referenced JavaScript, and referenced CSS bytes matched `web/dist`. A clean profile received HTTP 401 from `/api/admin/session` before login.
- The retained evidence is redacted. A disposable one-time key appeared in one diagnostic tool result during the test. The fixture database was removed to invalidate that key.

## Shell and session results

| Case | Expected behavior | Observed result |
|---|---|---|
| Startup signed out | Check session without a shell flash and show an empty, labeled form after 401 | Observed the checking state and then the admin password form. No authenticated shell or SSE was active before authentication. |
| Login | A real valid password restores the shell and CSRF in memory | Signed in through `POST /login`; the URL hash remained `#/overview`. No session or CSRF value was persisted in local or session storage. |
| Blank password | Link empty-field validation and send no login request | An empty submit remained associated with the labeled password field and was stopped by validation. |
| Required shell controls | Render 12 local route links on desktop and the 4-link quick bar plus All pages on mobile | Desktop exposed 12 links from the one route catalog. Mobile exposed Overview, Cost, Providers, Logs, and More. |
| Route and title parity | All route IDs reach the corresponding mounted view and set the page title | Reached all 12 views via hashes, desktop links and the mobile drawer. Active links, main names, titles, the legacy hash spelling, history back/forward and current-link history preservation passed. The final build also verified all four mobile quick links. |
| Unknown hash | Render Overview without changing URL history as a fallback | `#unsupported-route` selected Overview while retaining the unknown hash. No corrective `pushState` write was observed. |
| Skip link | Move focus to main without changing the route hash | Activated `Skip to main content`; focus moved to `main#main-content` and the hash stayed unchanged. |
| Drawer | Both triggers expose the 12 links and restore focus on dismiss | Both openers showed all 12 links and focused Close all pages. Explicit close restored each opener. Escape restored the header opener. New route selection focused main. Desktop resize closed the final drawer and focused the active desktop link. |
| Theme | Update root theme immediately and preserve it in memory if storage throws | Theme toggle changed `data-theme`, the `.dark`/`.light` class, canvas and action label. With a synthetic `SecurityError` for storage access, switching still worked and focus stayed on the theme control. |
| Legacy route boundary | Existing page views continue to mount inside a scoped legacy subtree | Exercised every route. `OverviewPage` retained `liveTick`; `LogsPage` retained `liveLogs` and `sseConnected`. |
| Embedded response checks | Gateway serves the exact current build and a fresh session is unauthenticated | Exact HTML/JS/CSS comparisons passed. The initial session endpoint returned 401. |

## Real gateway operations

- Created and edited a disposable Gateway Key through the existing page. Create returned the one-time key and a readback after mutation confirmed the current session and same-origin CSRF path.
- Sent one normal `/v1/chat/completions` request through the gateway using the temporary key and synthetic model/message data. With no provider configured, the gateway returned 503 and emitted a real `request_log` event. Live Logs displayed the new row and its 503 status.
- No upstream key, paid credential, production database or external provider was used.
- Confirmed logout returned HTTP 200, closed the event stream, preserved the hash and focused the sign-in heading. The next session read returned 401.
- A separate embedded fixture used a six-second session lifetime. Navigating to Settings after expiry triggered a protected 401, showed the expiry notice and focused the sign-in heading while retaining the destination hash. Restarting the normal fixture with its database intact showed the browser's native event stream reconnecting successfully.
- The Rust integration regression `test_admin_auth_csrf_ssrf_and_persistence` passed. The browser checks for throttling, failed logout and delayed callbacks still need evidence.

## Viewport and accessibility observations

- At 320×720, `document.body.scrollWidth` was 320px on sign-in, shell and Gateway Keys. The all-pages drawer scrolled within its viewport and retained all 12 route links.
- At 1280×800, the desktop sidebar was visible and the mobile quick bar was hidden.
- axe-core 4.11.2 found zero WCAG 2.1 A/AA violations in the final build's sign-in, mobile Providers shell and open drawer in both modes. The desktop Logs probe found unnamed selects and light-mode table-header contrast (4.34:1) inside the legacy Logs view scheduled for Phase 3.
- Focus accent measured 3.38:1 against the light canvas and 5.50:1 against the dark canvas. The primary sign-in button uses HeroUI's eclipse foreground against the accent surface at 4.81:1. Browser zoom, reduced-motion behavior and a full manual assistive-technology pass remain pending.
- Standalone shared components were exercised in the Wave 2 fixture. See SHARED-DATA-01, SHARED-FORM-01, SHARED-OVERLAY-01 and SHARED-PAGE-01 in [the Wave 2 summary](01-02-SUMMARY.md). Redacted captures are available for [sign-in](01-sign-in-mobile.png) and [the final mobile drawer](01-drawer-mobile.png).
- The isolated browser showed an existing development HMR `createRoot` console error from repeated changes to the temporary preview. The final embedded production page loaded and rendered without a JavaScript error attributable to the shell.

## ASVS v5.0.0 Level 1 disposition

- V1/V2: Runtime values render as text. Auth response objects require `ok === true` and a nonempty CSRF string where applicable.
- V3: Requests remain same-origin; mutation uses the existing CSRF header. Theme state is the only browser preference persisted. Cookie security was set to `COOKIE_SECURE=false` solely for this loopback HTTP fixture.
- V6–V8: The server gates protected routes; the new client shell appeared only after authenticated session confirmation. The fresh profile received a session 401.
- V14/V16: Auth transitions clear live rows and scoped notifications. The retained report and captures omit fixture credentials and session values.
