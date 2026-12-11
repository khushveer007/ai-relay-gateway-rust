# Phase 03 Plan 03 Browser Evidence

## Fixture

- On 2026-12-11, a fresh local debug gateway embedded the production frontend with `rust-embed/debug-embed`. It used an isolated SQLite database and deterministic local upstream. Private upstream access was enabled only for the fixture, which returned HTTP 200 for real relay traffic before and after restore.
- Gateway readiness returned HTTP 200 and a signed-out session request returned HTTP 401. The embedded index and every referenced script and stylesheet matched the current frontend build byte for byte. The user approved the Settings tracer, and final acceptance used disposable Chromium sessions.

## Real gateway and browser results

| Case | Observation |
|---|---|
| Settings and audit | An authenticated API write seeded a 0.75-hour balance refresh interval. The browser sent one partial PUT at the 40-attempt upper boundary. Authenticated readback confirmed the new value, preserved 0.75 hours, an incremented config version, and a `settings.update` audit entry. |
| SQLite backup | The browser downloaded the server-provided `ai-relay-gateway-backup.sqlite` filename. HTTP 200 returned `application/x-sqlite3` and an attachment header. The saved file had the SQLite header signature and the action displayed completion. |
| Configuration export | The browser downloaded dated JSON containing the expected provider, routes, and encrypted key fields. The inspected JSON excluded plaintext fixture credentials. The action displayed completion. |
| Restore cancellation | Enter opened the native file picker. The dialog showed the selected filename, focused Keep current configuration, and stayed open on a backdrop click. Escape and the safe button each cleared selection, restored picker focus, and allowed selecting the same file again. They sent zero restore POSTs. Settings, config version, provider count, and route count read back unchanged. |
| Restore outcomes | Malformed JSON was rejected locally before a POST. Explicitly confirming syntactically valid JSON with an incompatible shape returned real HTTP 422 and showed separate gateway feedback. The confirmed same-key export sent one write and returned one provider and two routes, including the default route. Provider and route names, restored settings, config version, and real relay traffic read back successfully. |
| Maintenance | One keyboard-triggered POST returned the full report. Its rendered plain text matched the complete response, and the page showed completion and a timestamp. The real audit recorded both downloads, restore, and maintenance. |

## Controlled browser responses

| Case | Observation |
|---|---|
| Settings validation and independent reads | Blank, off-step, and above-bound edits sent zero writes and focused the first invalid field. A rejected PUT retained the draft and stored values. A successful PUT with controlled follow-up read failures retained the stale version and audit. Retrying each region sent only its own GET. |
| Scoped download errors | Controlled HTTP 503s produced distinct persistent feedback for each format. While SQLite waited, repeated activation emitted one GET and encrypted JSON remained operable. |
| Pending restore | Before forwarding the one confirmed POST to the real gateway, the dialog displayed Restoring configuration. Escape and repeat activation could not dismiss the dialog or add requests. |
| Pending maintenance and failed rerun | Before forwarding the delayed real POST, the page displayed Running maintenance. Repeated activation emitted one request. A later controlled HTTP 503 displayed persistent failure and retained the exact previous report and timestamp under Last successful run. |
| Audit variants | Controlled audit responses displayed zero, one, and 50 entries, along with a readable denied status, unavailable IP, and full long summary. |

## Layout and accessibility

- Settings and Backup & Restore fit at 320, 768, and 1440 CSS px in both themes. The Settings fields used one, two, and three columns respectively. Arrow Right scrolled the named audit region at 320 px.
- At 320 × 480 CSS px, a controlled long filename remained readable in the scrollable dialog body in both themes. The heading and both actions stayed inside the viewport. Escape returned focus to the picker. A controlled long report wrapped and scrolled with Arrow Down in its named focusable region.
- Scoped Chromium axe checks passed for Settings in both themes and Backup & Restore in dark mode. Standalone screen-reader navigation remains unverified.

## ASVS Level 1 and regressions

- The existing same-origin session handling and CSRF header protect administrative requests. The reviewed in-memory bundle is bound to explicit confirmation and cleared on cancel or completion. The action guards and keyboard checks covered duplicate requests and cancellation. Restore feedback uses the gateway HTTP status to avoid displaying data interpolated from an uploaded bundle.
- Evidence records observable metadata and excludes bundle bodies, database bytes, and credentials. The review found no high or critical findings on the changed surfaces.
- Frontend typecheck and production build passed. Vite reported its existing chunk-size advisory. `test_admin_auth_csrf_ssrf_and_persistence` passed through `rust:1-bookworm` using the matching Rust source and integration test.
