# Phase 02 Plan 01 Browser Evidence

## Fixture

- On 2026-12-10 the local host ran Node 22.22.1, Docker 29.10.1 and Playwright 1.65.2 with Chromium 159.0.815.4.6. Each browser run used a disposable context. The final acceptance origin was `http://127.0.0.1:32775`.
- The fixture came from the checkout's Dockerfile and ran as a private image with a fresh SQLite volume. The upstream ran on a temporary Docker network and served a deterministic model catalog, zero and positive custom balances, HTTP 402 quota and HTTP 503 failures. The test fixture enabled private upstreams and used HTTP cookies on loopback.
- The embedded index and all four asset references matched the exact Docker web-builder output byte for byte. The assets were `index-DNQunL79.js`, `icons-EmN7qAsH.js`, `charts-B1JOFnqO.js` and `index-CmtUrw-k.css`. Gateway readiness returned HTTP 200 and a fresh session request returned HTTP 401.
- Frontend typecheck and production build passed after each task. Vite reported its chunk-size advisory. The `test_admin_auth_csrf_ssrf_and_persistence` integration test passed with `cargo test --locked --test integration test_admin_auth_csrf_ssrf_and_persistence -- --exact` in `rust:1-bookworm` using Rust 1.100.1 and BuildKit's Cargo cache.
- Fixture containers, SQLite volumes, private network, credentials file and disposable browser contexts were removed at the end of testing.

## Providers

| Case | Actual gateway and browser result |
|---|---|
| Creation and readback | The first slice started signed out with zero providers. The HeroUI form returned HTTP 201, showed the new row and matched the ID and five wire formats in the next GET. In the final fixture the table showed zero, one and multiple providers. |
| Settings | The gateway readback preserved weighted strategy, translation, two model mappings, allowlist, 19,000 ms request timeout, 44,000 ms stream idle timeout, concurrency 3, circuit threshold 4 and cooldown 50 s, custom balance, manual recheck with a fractional interval, test model, disabled usage parsing, extra header, drop rule, initial key and default-route attachment. Blank edits cleared test model, balance path and balance JSON field path. |
| Diagnostics | Connection Test showed the model count and latency for success, and gateway semantic failure with upstream HTTP 503 for the failing fixture. Models returned and persisted the catalog. Check Balances displayed numeric zero and a separate per-key upstream failure. The previous Models result stayed visible. A provider configured with balance mode None showed the unsupported explanation. |
| Lifecycle | Disable and Enable returned successful responses and read back the corresponding state. Delete opened with Keep provider focused and ignored Escape. Keep provider restored More focus and preserved the record. Confirmed delete removed the provider, its key and its default-route attachment in subsequent GETs. |
| Error and accessibility | Blank submit focused Provider name. A simulated failed refresh retained the previous provider row with a retry. A valid long provider name wrapped within the named local table region. |

## API Keys

| Case | Actual gateway and browser result |
|---|---|
| Add and filter | The fresh page showed No API keys yet. Repeated bulk input across comma and newline separators reported 2 added and 1 duplicate skipped. Provider and status filters changed the displayed rows and showed a distinct filtered-empty state. |
| Edit and limits | The default weight was 1. A blank cap created a stored null; explicit 0 persisted and displayed as uncapped. Editing the null-cap key persisted the revised alias, priority and weight with a null cap. Editing cap 7 to a blank value returned a successful acknowledgment, while a separate GET still returned 7. The page displayed 7 and explained that the gateway retained it. |
| Test and Recheck | The quota fixture returned upstream HTTP 402. The row showed the Test operation, disabled both action controls while pending, sent one Test request and read back exhausted state. Recheck against the positive custom balance returned reactivated, and subsequent GET returned active. The response stayed attached to that row across filters and refresh. |
| Balances | A second key passed Test and displayed a separate zero balance result. The provider with balance mode None produced unsupported status. Refresh preserved each result on its original row. |
| Retention | A simulated provider lookup failure left key rows and diagnostics available. A simulated key refresh failure retained its collection and a retry recovered. A simulated bulk-add failure retained the current draft for retry. Opening Add Keys after a successful add had empty secret text. |
| Lifecycle | Disable and Enable read back disabled and active respectively. Keep key received initial focus and restored More focus when canceled. Escape left the destructive overlay open. Confirmed delete removed the selected ID while preserving other keys. |
| Redaction | Complete disposable upstream key strings were absent from the rendered text and DOM after the workflows. Gateway DTOs showed aliases and hints. The fixture and this report omit admin credentials, upstream key strings, CSRF, cookies and session tokens. |

## Layout and accessibility

- Verified both views in light and dark at 320, 768, 1024 and 1440 CSS px. Phone/tablet/desktop gutters measured 16/24/32 px. The authenticated main fit the viewport throughout the shell transition and the hint matched measured overflow.
- At 320 px both named table regions accepted keyboard and touch scrolling, preserved visible focus and exposed the final row's More menu through the keyboard. A 2× pinch zoom and a 720 CSS px, 2× device-scale desktop layout check passed. These exercised Chromium emulation and layout.
- In both themes an empty create or bulk-add submission focused the first required field. Dark-theme validation also covered repeated Tab navigation within the dialog, Escape dismissal and opener restoration. Scoped axe checks on both populated views reported no WCAG A/AA findings in light or dark after adjusting action and table-label contrast. Automated checks covered the rendered views and do not represent a separate assistive-technology review.

## ASVS v5.0.0 Level 1

| Scope | Evidence |
|---|---|
| V3 and V6–V8 | Session and CSRF regression passed on the existing same-origin routes. A new requester received 401. Confirmations required an explicit destructive action, and cancellation preserved data. |
| V4, V5 and V12 | Validation focused the relevant required input. Provider and key responses stayed text-rendered. SSRF regression passed with production defaults and the local-only mock ran with the fixture setting. |
| V14 and V16 | Stored key rows display hints only. The successful input clears and the failed input remains in its open draft. The final DOM and retained output were checked for key plaintext. |

No open high or critical finding was identified for the Provider and API Keys changes.

## Review follow-up

A fresh loopback gateway built with the updated console passed Chromium checks at 320 × 480 CSS px. The provider footer submit button remained in the viewport and associated with its form. Renaming a provider seeded through the admin API retained a model-map key containing a literal equals sign and an empty custom header. The embedded index matched the final local frontend build byte for byte. These checks used cached debug compilation with explicit asset embedding.
