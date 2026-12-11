# Phase 03 Plan 01 Browser Evidence

## Fixture

- On 2026-12-11, a fresh unpublished debug gateway embedded the production web build via `rust-embed/debug-embed`. The final loopback instance used a disposable SQLite database and deterministic local OpenAI-compatible upstreams. Private upstream access and HTTP session cookies were enabled for the fixture.
- Readiness returned HTTP 200. A signed-out request to the admin session endpoint returned HTTP 401. The embedded index, `index-BWGI91Nq.js`, `icons-wzkADUnd.js`, `charts-CMDMlqHG.js`, and `index-BNbf_J19.css` matched `web/dist` byte for byte.
- An incognito T3 preview verified sign-in and the successful empty Overview. A separate disposable Playwright Chromium context handled the final checks after the preview tab came under human control.
- Frontend typecheck and production build passed. Vite reported the existing chunk-size advisory.

## Actual gateway and browser results

| Case | Observed result |
|---|---|
| Empty and one-provider states | Fresh Overview showed no traffic and no configured providers. After adding one provider without keys, refresh kept the empty traffic state and showed a single provider, its no-keys text and the API Keys link. |
| Live traffic and keyboard focus | With 1h selected, Enter opened traffic data. A real relay request returned HTTP 200. The durable table incremented from zero to one request with zero failovers and errors. The selected range, open disclosure and focused disclosure button survived the automatic update. |
| Overview metrics and key pools | The gateway readback reported version 1.0.0, four requests since boot, four successful requests, one request with failover, average latency and TTFB of 13 ms, and zero average overhead. Browser metric checks matched requests, average latency, spend and the 30-day estimate. The key pool and attention section showed the exhausted quota key and its alias after the quota failure. The gateway health readback reported an exhausted key in the same provider. |
| Analytics ranges and values | 24h was the default. The 1h, 7d and 30d selections returned and displayed 1, 168 and 720 hours. At 24h the gateway returned $0.0114 spend, $0.0016 cache read savings, 28 input tokens, 12 output tokens and 8 cache read tokens. The browser displayed the $0.342 30-day estimate and $2.85 per 1,000 requests. |
| Ranked provider bars and table | Alpha and Beta each contributed $0.0057 and 50%, in alphabetical order with request counts of 2 and 1 respectively. The unpriced provider stayed visible with one request, $0.00 and 0%. Each bar's value and percentage matched the accessible table. |
| Attempts and key failures | A local quota response triggered one EXHAUSTED attempt and a successful failover. The gateway reported four OK attempts, one EXHAUSTED attempt and one EXHAUSTED key failure. Analytics showed the failing key's alias. |

## Controlled browser responses

| Case | Observed result |
|---|---|
| Independent failures | HTTP 503 on initial health and provider metadata reads left the working traffic table visible and allowed names to fall back to IDs. Retry health restored the gateway status while the metadata error persisted. Retry providers restored the key pools without closing the traffic table. |
| Non-closed circuit | A modified health response reported Alpha half open with two consecutive failures. Overview displayed the provider, circuit state and both failures in Needs attention. |
| Slow or failed range | A delayed 7d response arrived after the 1h selection and did not replace it. A subsequent failed 24h read retained its visible 1h chart and table with the actual range label. Retry loaded 24h. |
| Event during range change | A controlled key-status event followed immediately by a range change produced both the initial statistics read and a trailing refresh for the newly selected range. |
| Missing samples and measured zero | Adjacent buckets with the same abbreviated minute label had different timestamps and appeared chronologically. Missing cost, latency and cache read tokens displayed as Unavailable. The second sample kept $0.00, 0 ms and 0 tokens. An unavailable aggregate cost kept the Analytics projection unavailable. |
| Provider fallback and ties | With no positive spend, Analytics displayed request values and shares of 50%, 25%, 25% and 0%. Equal values and equal provider display names sorted by ID, verified by the distinct TTFB cells. Unknown provider names used provider IDs. Model bars fell back to request counts. |

## Layout and accessibility

- Both views fit at 320, 768 and 1440 CSS px in light and dark with chart tables open. At 320 px the Analytics provider table scrolled horizontally from its named region using the keyboard. Long model names and key labels wrapped. The updated chart tooltip stayed inside the chart at phone width.
- Scoped axe checks found no WCAG 2.1 A/AA violations on either populated view in either theme. SVG chart-axis labels measured at least 17.72:1 in light mode and 17.27:1 in dark mode. Data markers measured at least 3.68:1 in light mode and 4.81:1 in dark mode.
- A grayscale browser pass confirmed distinct solid, dashed and dotted legend samples and marker sizes. Keyboard interaction and table semantics were verified in Chromium. Navigation with a standalone screen reader is pending.

## ASVS Level 1

- The views use the authenticated same-origin JSON endpoints and existing event feed. An authenticated fixture request to create a provider without CSRF returned HTTP 403. The fixture originated on loopback.
- Provider, model, key status, and attempt labels render as React text. The Overview DOM showed key aliases or masked hints and was checked for the absence of the fixture's complete upstream keys. This report contains only sanitized values.
- Range changes abort obsolete reads. Event refreshes coalesce and perform a trailing statistics read after durable log flush. The browser confirmed the final-event case with no further request or manual refresh.
- The review found no open high or critical issues in the changed surfaces.
