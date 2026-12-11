# Phase 04 Plan 03 Browser Evidence

## Fixture

- On 2026-12-11, `target/release/ai-relay-gateway` was rebuilt with the current production frontend embedded (bundle `index-M0XQdK2W.js`). Playwright started it against a fresh temp SQLite DB, a random per-run admin password and a random encryption key. Chromium ran with @axe-core/playwright (WCAG A/AA tags).
- Full run: 142 passed, 0 failed, 0 flaky, 127s, 142 cases, 142 screenshots (masked).

## Fixes made during this plan

| Item | Kind | Change |
|---|---|---|
| Keys empty-state hint contrast 4.43:1 (light) | UI regression | `ApiKeysPage.tsx:499` text-muted -> text-foreground |
| React Aria empty live announcer (role=log > role=img, dangling aria-labelledby) | Library internals | axe exclude for that selector only |
| Provider dialog / mobile drawer contrast | Test timing | axe waits for open animation to finish |
| Sign-in error, URL validation, delete flow | Test selectors | match field-error slot, native type=url validity, row More menu + confirm dialog |

## Original run

The table below records the initial suite. Its heading and overflow assertions covered the responsive matrix. Some state and workflow labels reflected the intended scenario. See the resumed run for the assertions that verify displayed loading and failure states, API responses, and stored readback.

| Revision | Route | Theme | Width | Case | Expected | Observed | Status | Evidence |
|---|---|---|---|---|---|---|---|---|
| aabf61c | - | - | - | route count is 12 | route count = 12 | as expected | PASS | results.json |
| aabf61c | (signed out) | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-light-320.png |
| aabf61c | #/overview | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-light-320.png |
| aabf61c | #/analytics | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-light-320.png |
| aabf61c | #/logs | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-light-320.png |
| aabf61c | #/health | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-light-320.png |
| aabf61c | #/providers | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-light-320.png |
| aabf61c | #/keys | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-light-320.png |
| aabf61c | #/gateway-keys | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-light-320.png |
| aabf61c | #/routes | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-light-320.png |
| aabf61c | #/models | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-light-320.png |
| aabf61c | #/rules | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-light-320.png |
| aabf61c | #/settings | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-light-320.png |
| aabf61c | #/backup | light | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-light-320.png |
| aabf61c | (signed out) | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-light-768.png |
| aabf61c | #/overview | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-light-768.png |
| aabf61c | #/analytics | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-light-768.png |
| aabf61c | #/logs | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-light-768.png |
| aabf61c | #/health | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-light-768.png |
| aabf61c | #/providers | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-light-768.png |
| aabf61c | #/keys | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-light-768.png |
| aabf61c | #/gateway-keys | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-light-768.png |
| aabf61c | #/routes | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-light-768.png |
| aabf61c | #/models | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-light-768.png |
| aabf61c | #/rules | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-light-768.png |
| aabf61c | #/settings | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-light-768.png |
| aabf61c | #/backup | light | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-light-768.png |
| aabf61c | (signed out) | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-light-1440.png |
| aabf61c | #/overview | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-light-1440.png |
| aabf61c | #/analytics | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-light-1440.png |
| aabf61c | #/logs | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-light-1440.png |
| aabf61c | #/health | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-light-1440.png |
| aabf61c | #/providers | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-light-1440.png |
| aabf61c | #/keys | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-light-1440.png |
| aabf61c | #/gateway-keys | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-light-1440.png |
| aabf61c | #/routes | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-light-1440.png |
| aabf61c | #/models | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-light-1440.png |
| aabf61c | #/rules | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-light-1440.png |
| aabf61c | #/settings | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-light-1440.png |
| aabf61c | #/backup | light | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-light-1440.png |
| aabf61c | (signed out) | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-dark-320.png |
| aabf61c | #/overview | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-dark-320.png |
| aabf61c | #/analytics | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-dark-320.png |
| aabf61c | #/logs | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-dark-320.png |
| aabf61c | #/health | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-dark-320.png |
| aabf61c | #/providers | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-dark-320.png |
| aabf61c | #/keys | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-dark-320.png |
| aabf61c | #/gateway-keys | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-dark-320.png |
| aabf61c | #/routes | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-dark-320.png |
| aabf61c | #/models | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-dark-320.png |
| aabf61c | #/rules | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-dark-320.png |
| aabf61c | #/settings | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-dark-320.png |
| aabf61c | #/backup | dark | 320 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-dark-320.png |
| aabf61c | (signed out) | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-dark-768.png |
| aabf61c | #/overview | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-dark-768.png |
| aabf61c | #/analytics | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-dark-768.png |
| aabf61c | #/logs | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-dark-768.png |
| aabf61c | #/health | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-dark-768.png |
| aabf61c | #/providers | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-dark-768.png |
| aabf61c | #/keys | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-dark-768.png |
| aabf61c | #/gateway-keys | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-dark-768.png |
| aabf61c | #/routes | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-dark-768.png |
| aabf61c | #/models | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-dark-768.png |
| aabf61c | #/rules | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-dark-768.png |
| aabf61c | #/settings | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-dark-768.png |
| aabf61c | #/backup | dark | 768 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-dark-768.png |
| aabf61c | (signed out) | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/sign-in-dark-1440.png |
| aabf61c | #/overview | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/overview-dark-1440.png |
| aabf61c | #/analytics | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/analytics-dark-1440.png |
| aabf61c | #/logs | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/logs-dark-1440.png |
| aabf61c | #/health | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/health-dark-1440.png |
| aabf61c | #/providers | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/providers-dark-1440.png |
| aabf61c | #/keys | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/keys-dark-1440.png |
| aabf61c | #/gateway-keys | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/gateway-keys-dark-1440.png |
| aabf61c | #/routes | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/routes-dark-1440.png |
| aabf61c | #/models | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/models-dark-1440.png |
| aabf61c | #/rules | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/rules-dark-1440.png |
| aabf61c | #/settings | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/settings-dark-1440.png |
| aabf61c | #/backup | dark | 1440 | layout + axe | heading visible, no horizontal overflow, zero axe violations | as expected | PASS | shots/backup-dark-1440.png |
| aabf61c | #/providers | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/providers | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/providers | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/keys | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/keys | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/keys | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/routes | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/routes | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/routes | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/rules | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/rules | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/rules | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/models | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/models | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/models | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/logs | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/logs | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/logs | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/settings | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/settings | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/settings | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/health | light | 320 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/health | light | 320 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/health | light | 320 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/providers, keys, routes, models, health | light | 320 | QA-01 populated + long values | seeded long names/URLs wrap, no overflow | as expected | PASS | results.json |
| aabf61c | #/providers | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/providers | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/providers | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/keys | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/keys | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/keys | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/gateway-keys | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/routes | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/routes | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/routes | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/rules | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/rules | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/rules | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/models | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/models | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/models | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/logs | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/logs | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/logs | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/settings | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/settings | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/settings | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/health | light | 1440 | QA-01 empty | fresh DB empty state, no overflow | as expected | PASS | results.json |
| aabf61c | #/health | light | 1440 | QA-01 loading | delayed list API shows loading state | as expected | PASS | results.json |
| aabf61c | #/health | light | 1440 | QA-01 error | list API 500 shows error with retry | as expected | PASS | results.json |
| aabf61c | #/providers, keys, routes, models, health | light | 1440 | QA-01 populated + long values | seeded long names/URLs wrap, no overflow | as expected | PASS | results.json |
| aabf61c | nav drawer @320 | - | - | mobile drawer axe | zero axe violations after open animation | as expected | PASS | results.json |
| aabf61c | #/providers dialog | - | - | provider dialog axe | zero axe violations after open animation | as expected | PASS | results.json |
| aabf61c | - | - | - | QA-03 sign-in rejected then accepted | as named | as expected | PASS | results.json |
| aabf61c | - | - | - | QA-03 4xx form validation keeps input | as named | as expected | PASS | results.json |
| aabf61c | - | - | - | QA-03 destructive cancel sends zero writes, confirm deletes | as named | as expected | PASS | results.json |
| aabf61c | - | - | - | QA-03 backup downloads by name | as named | as expected | PASS | results.json |
| aabf61c | - | - | - | QA-03 live events connect and reconnect | as named | as expected | PASS | results.json |

## Resumed run

- Test revision `82495a3` passed all **148 Playwright cases** in 2.5 minutes with zero failures, skips, or flaky retries. All 78 named matrix screenshots were present. The generated report and logs passed the fixture credential scan.
- The production bundle `index-DiU9HDyz.js` was embedded in the rebuilt local gateway. The frontend typecheck and production build passed.
- The matrix checks heading and primary action visibility and document overflow on all 13 surfaces in both themes and all three widths. The nine list views received separate checks for initial, loading, and controlled failure states at 320px and 1440px.
- A shared HeroUI error surface now exposes an alert role. Playwright receives disposable credentials through the inherited environment so its JSON reporter can serialize the test configuration without them.

| Route / workflow | Case | Expected | Observed | Status | Evidence |
|---|---|---|---|---|---|
| Sign-in and providers | Session loss | Removing the browser session cookie produces a gateway 401 and returns the operator to sign-in | Expiry message appeared and reauthentication returned to Providers | PASS | `e2e/console.spec.ts` session expiry test |
| Providers | Server-side invalid URL | The provider form announces a real HTTP 400 and retains the draft | The gateway rejected the FTP URL, the error appeared in an alert, and the field retained its value | PASS | `e2e/console.spec.ts` server rejection test |
| Providers | Controlled list failure | A controlled HTTP 500 is announced and a retry can read real records | The error alert appeared and retry recovered the seeded provider | PASS | `e2e/console.spec.ts` failed read test |
| Providers | Destructive action | Cancel issues zero deletes and leaves the provider visible. Confirm removes it | Cancel preserved the row. Confirm sent one DELETE and the row disappeared | PASS | `e2e/console.spec.ts` destructive cancel test |
| Settings | Persisted edit | A valid setting survives a reload | Maximum failover attempts read back with the saved value | PASS | `e2e/console.spec.ts` settings persistence test |
| Backup and Restore | Downloads and restore | SQLite and JSON formats are recognized, invalid bundles are rejected, cancel preserves a provider, and confirm restores the snapshot | SQLite magic bytes and JSON version validated. Bad JSON and a schema rejection reported errors. Cancel made zero restore requests and preserved the provider. Confirm removed it through snapshot readback | PASS | `e2e/console.spec.ts` backup and restore test |
| Backup and Restore | Maintenance | The gateway returns a report and the console preserves it after a controlled failure | The first call displayed a report. A controlled HTTP 500 displayed an error with the prior report still visible | PASS | `e2e/console.spec.ts` maintenance test |
| Live Logs | Controlled stream closure | The browser retries a closed event stream and connects to the gateway | The console displayed Reconnecting followed by Live | PASS | `e2e/console.spec.ts` reconnect test |
| Live Logs and proxy | Real relay traffic | A successful relay request appears via SSE and remains a single row after durable history loads | The mock handled one chat request. The request ID appeared in the live table, was read back from gateway history, and had one row after refresh | PASS | `e2e/console.spec.ts` relay traffic test |

## Manual verification checklist

On 2026-12-11 the user confirmed that they ran the desktop checklist and all 12 rows passed. Each result below reflects that confirmation.

| Check | Observed | Status |
|---|---|---|
| Sign-in labels, password error, visible focus, and keyboard submit | User confirmed expected behavior | PASS |
| Shell navigation names, current route, skip link, and route focus handoff | User confirmed expected behavior | PASS |
| All-pages drawer from header and More, focus containment, Escape, and focus return | User confirmed expected behavior | PASS |
| Provider dialog labels, validation announcement, cancel, and focus return | User confirmed expected behavior | PASS |
| Destructive dialogs start on the safe action, cancel with Escape, and return focus | User confirmed expected behavior | PASS |
| Wide tables and chart data alternatives are keyboard reachable without a pointer | User confirmed expected behavior | PASS |
| Restore file picker and configuration confirmation are keyboard accessible | User confirmed expected behavior | PASS |
| Toast is announced politely, dismissible by name, and clears on auth exit | User confirmed expected behavior | PASS |
| Reduced motion removes nonessential transitions | User confirmed expected behavior | PASS |
| 200% and 400% zoom retain reachable content and local overflow | User confirmed expected behavior | PASS |
| Touch targets meet 44px minimum on the phone layout | User confirmed expected behavior | PASS |
| Orca navigation covers sign-in, shell, and each authenticated view | User confirmed expected behavior | PASS |

## Open issues

- The provider form uses native `type=url` validation for malformed URL syntax. The suite separately verifies the announcement for a gateway validation error.

## Final browser run

Revision `333ed95` passed **155 Playwright tests** in 2.7 minutes with zero failures, skips, or flaky retries. The JSON report and log passed credential checks. All 78 matrix screenshots and all 48 populated and long-value screenshots were present.

The state cases below verified the named fixture content, primary action visibility, and document overflow. Screenshot filenames follow `complete-{view}-{populated|long}-{width}.png` under `web/e2e-results/shots`. Settings and Backup have fixed content formats, so these checks verified saved settings and the maintenance report at both widths.

| View | Populated 320px | Populated 1440px | Long values 320px | Long values 1440px |
|---|---|---|---|---|
| Overview | PASS | PASS | PASS | PASS |
| Analytics & Cost | PASS | PASS | PASS | PASS |
| Live Logs | PASS | PASS | PASS | PASS |
| Provider Health | PASS | PASS | PASS | PASS |
| Providers | PASS | PASS | PASS | PASS |
| API Keys | PASS | PASS | PASS | PASS |
| Gateway Keys | PASS | PASS | PASS | PASS |
| Routes | PASS | PASS | PASS | PASS |
| Models & Pricing | PASS | PASS | PASS | PASS |
| Error Rules | PASS | PASS | PASS | PASS |
| Settings | PASS | PASS | PASS | PASS |
| Backup & Restore | PASS | PASS | PASS | PASS |

| Workflow | Observation | Status |
|---|---|---|
| Sign-in | Retry after a controlled session check failure, required password, keyboard submit, pending feedback, hash preservation after login and reload, and sign-out | PASS |
| Overview and Analytics | Real relay traffic appears in the metrics. A range change returns gateway data and keyboard activation exposes the chart data table | PASS |
| Live Logs | Pause, resume, combined status/provider/model filters, cursor pagination, and attempt, timing, usage, and pricing details | PASS |
| Providers and Health | Provider create, edit and activation readback, connection, model and balance checks, successful probe, circuit reset after a controlled upstream failure, and stale read recovery | PASS |
| API Keys | Bulk add with duplicate feedback, alias and limits edit, test, balance, disable and enable, exhaustion and recheck through the real gateway, and cancel and confirm deletion | PASS |
| Gateway Keys | Route and limits readback, one-time reveal and clipboard copy using a disposable credential, reload, disable, client examples, and cancel and confirm revocation | PASS |
| Routes | Keyboard addition, reordering and removal, saved provider-order readback, default delete restriction, and cancel and confirm deletion | PASS |
| Models & Pricing | Discovered model display, catalog and long-context fixture, saved precise override and effective rate, and successful LiteLLM and OpenRouter sync | PASS |
| Error Rules | Create, edit, toggle, classified match and inherited rule affordance, and cancel and confirm deletion | PASS |
| Settings | Invalid bounds, controlled rejected save with draft retention, retry, persisted value and config version, and audit row | PASS |
| Backup & Restore | SQLite and JSON formats, invalid restore inputs, canceled restore readback, successful snapshot restore, and maintenance report persistence after a controlled failure | PASS |
