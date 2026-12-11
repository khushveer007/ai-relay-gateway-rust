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

## Results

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

## Manual assistive-technology checks

| Check | Status |
|---|---|
| Orca screen-reader navigation of sign-in, shell and each view | OUTSTANDING (needs Orca and the user at the desktop) |
| Keyboard-only walkthrough with a screen reader | OUTSTANDING |

## Open issues

- The provider form uses native `type=url` validation (browser bubble), unlike the other forms that use `validationBehavior="aria"`. Recorded only; outside this plan.
- Secret grep: see the commit step.
