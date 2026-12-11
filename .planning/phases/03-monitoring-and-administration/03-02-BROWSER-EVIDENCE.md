# Phase 03 Plan 02 Browser Evidence

## Fixture

- On 2026-12-11, a fresh unpublished debug gateway embedded the current production web build with `rust-embed/debug-embed`. The gateway used a disposable SQLite database and two deterministic local upstream ports. Only the fixture enabled private upstream access and HTTP session cookies.
- Gateway readiness returned HTTP 200 and signed-out admin session discovery returned HTTP 401. The served index and every referenced JavaScript and CSS asset matched `web/dist` byte for byte.
- The tracer used a disposable incognito preview. The user verified the expanded `monitoring-beta` row. The final acceptance used fresh Playwright Chromium contexts.

## Real gateway and browser results

| Case | Observed result |
|---|---|
| Live-to-durable identity | A real HTTP 200 relay emitted a live row. Enter expanded it while the log ID was pending. The next authenticated history read returned its durable ID. The request stayed expanded under one request ID and the same disclosure retained focus. |
| Ordered request detail | A real HTTP 503 upstream attempt preceded the HTTP 200 failover. The two attempts appeared in provider order, followed by Request context, Timing, Usage, and Pricing. The browser displayed full model text, the exact pricing match and cache-read savings. Enter and Space opened two independent disclosures. |
| Pause and history | A real relay request arrived while Logs was paused. The existing visible row stayed in place and Resume displayed the buffered request. |
| Durable cursor and model filter | A fresh browser received 50 rows from 58 real durable requests. One older-page read was deliberately rejected with HTTP 503. The first 50 rows stayed visible and Retry older logs sent the same cursor. All 58 rows then appeared with unique identities and End of request logs. Enter applied a trimmed uppercase model query. An unmatched query showed the filtered empty state. Clear restored the unfiltered first page. |
| Empty and populated Health | The fresh database showed no providers. With one provider, the corresponding action was the only probe. The complete fixture displayed three providers, including a zero-key provider. The page and authenticated readback exposed gateway uptime, requests, SQLite size, stored logs, and the provider health and key counts. |
| Probe and independent feedback | The working fixture returned one model and the unhealthy fixture returned upstream HTTP 503. The successful admin response for the unhealthy probe retained its duration and detail and read back unhealthy. Probing the no-key provider displayed a distinct request failure. The other provider's reset stayed usable while the healthy probe was pending. |
| Circuit reset | Real relay failover opened the failing provider's circuit. Keyboard activation reset it, the authenticated readback confirmed closed, and the audit recorded `provider.circuit_reset`. The reset control disappeared and focus moved to that provider's heading. |

## Controlled browser responses

| Case | Observed result |
|---|---|
| Connection and duplicates | Holding the authenticated event request exposed Connecting to live updates before the real feed opened. Controlled error and open events exercised the Reconnecting and Live labels while paused. Two deliveries of the same payload entered the shared buffer during pause and appeared once on resume. |
| Filter agreement and races | Combined provider, failover and trimmed model criteria matched both the actual durable response and a controlled live payload. The error filter returned the real HTTP 400 row and excluded a controlled null status. A delayed older search could not replace the newer applied criteria. |
| Legacy rows and page overlap | An intercepted older page included an overlapping durable row and two rows without request IDs. The overlap rendered once. Both legacy rows retained distinct durable IDs and independent keyboard disclosures with No attempts recorded and unavailable pricing. |
| Health readback retry | The actual healthy probe completed before a browser-intercepted HTTP 503 on its follow-up health read. The successful probe stayed visible with a separate readback error. Retry health readback updated the collection without repeating a provider mutation. |

## Layout and accessibility

- Both pages fit at 320, 768 and 1440 CSS px in light and dark modes. At 320 px, the named request table region scrolled horizontally with Arrow Right while the page width stayed within the viewport.
- After adjusting the apply action and Health error text contrast, scoped axe checks reported zero WCAG 2.1 A/AA findings in the populated pages in both themes. Chromium covered the semantic table and keyboard interactions. Standalone screen-reader navigation remains pending.

## ASVS Level 1 and regressions

- Logs uses the existing authenticated same-origin event stream and history API. Probe and reset use the existing session and CSRF-protected endpoints. The fixture DOM omitted the complete disposable upstream and relay keys, and the report retains no credentials, headers, session material or prompts.
- Request and provider metadata render as React text. Obsolete log reads abort, the shared live buffer stays bounded, and a provider-scoped guard prevents overlapping mutations on that provider. The review found no open high or critical findings in the changed surfaces.
- Frontend typecheck and production build passed. Vite reported its existing chunk-size advisory. The two required Rust integration regressions passed through `rust:1-bookworm`.
