# Models & Pricing and Error Rules browser evidence

## Fixture

The final run used Chromium 159.0.8154.6 in disposable browser contexts and a current-source Docker gateway on host loopback. The plan had its own SQLite databases, disposable credentials and temporary model upstream. Separate databases covered the tracer, pricing task and final pair. The final build reused the Dockerfile stages with Rust 1.100.1, offline Cargo caching and explicit debug asset embedding. The exact Docker web-builder index and all four linked assets matched the served bytes. Readiness returned HTTP 200 and a fresh admin session returned HTTP 401.

## Models & Pricing

| Case | Observed result |
| --- | --- |
| Tracer approval | The production build and Chromium checks passed. Models was initially selected, both tabs had linked tabpanels, arrow keys selected Pricing and Models, and the hash remained `#/models`. The user's prior approval authorized using this passing browser evidence for the remaining checkpoint. |
| Model cursor and search | The real gateway returned 50 records and a cursor containing reserved URL characters, then the exact-case 51st ID. Chromium sent the encoded cursor, found the first and last IDs by exact search, and displayed the final ID's provider and `client-alias` mapping. A later-page HTTP 503 retained that row and scoped retry to the model request. The no-match and empty messages were distinct. |
| Resolution | The gateway returned Exact for an exact match in a shared family, Ambiguous with both named candidates and null selected price, Normalized for a distinct normalized family, Pinned for the configured alias, and No match for the unpriced final discovery. |
| Price cursor and provenance | The 51-price catalog returned the reserved-character cursor and final record as page two. A delayed later-page error kept the complete prior catalog and Retry fetched only prices. The main table showed catalog, saved override and effective base rates. Long-context rows showed base, unsupported, and a supported 128,000-token tier with separate rates. |
| Manual override | The editor loaded the saved input override of 0.9 USD per 1M and left inherited fields blank. A negative input focused its field. A simulated PUT failure retained 0 and 0.0001. A delayed retry accepted one PUT. API readback changed override base to `[0, 100, null, null]` and effective base to `[0, 100, 350000, 450000]` in rate-field order and pico units. Catalog base and catalog/effective/override tier remained equal to their independently recorded baseline. The tier output override remained 5,550,000. |
| Failed sync | A simulated sync HTTP 503 displayed the operation error and retained the saved price row and all six price provenance objects. |

### Live catalog sync

| Source | Include flagship models | HTTP | Synced | Observed | Scanned | Persisted last sync |
| --- | --- | --- | --- | --- | --- | --- |
| LiteLLM | On | 200 | 26 | 55 | 7,492 | 2026-12-10T23:54:07.761Z |
| OpenRouter | Off | 200 | 0 | 55 | 474 | 2026-12-10T23:54:09.632Z |

Each operation sent one POST with the selected source and checkbox value, disabled the pending action, matched the gateway report to the rendered counts, and verified the stored source and timestamp. LiteLLM changed the seeded familiar model's catalog rates. OpenRouter returned a successful scan with zero matching writes under this fixture. All six price provenance objects for the edited long-context model matched the post-save baseline after both syncs.

## Error Rules

| Case | Observed result |
| --- | --- |
| Defaults and scope | Editor opened at priority 100 with a 60-second cooldown and Enabled selected. The global editor persisted null provider ID and priority 0. The tester sent global ID 0 and defaulted to status 200. Blank status persisted for a provider body-regex rule. |
| Classifier and ordering | A harmless unmatched sample returned `UPSTREAM_ERROR` with null rule and cooldown. At 499, global rule #11 returned `CLIENT_ERROR` with null cooldown. At 500, #12 returned `UPSTREAM_ERROR` with null cooldown. The earlier rule won the equal-priority tie, and the list kept priorities 0, 0 and 1 in gateway order for those rules. A provider-specific rule #15 took precedence over the global 499 rule in the selected provider context. |
| Inherited and rate limit | Inherited provider rule #10 displayed Managed in Provider, exposed zero row actions, and classified the provider's 403 fixture with `INVALID_KEY` and null cooldown. A case-insensitive SSE body matched explicit rule #14 at status 200. It returned `RATE_LIMITED` with 91 seconds when Retry-After was present and 60 seconds without it. The tester displayed the action, matched rule, cooldown and reason. |
| Edit and activation | A delayed edit accepted one PUT and kept the editor open during Escape. The new non-rate action sent and persisted null cooldown. Disable and enable persisted and affected classification. The previous tester result remained visible through mutation readback. |
| Validation and failure | Missing status/regex and an inverted range focused validation feedback. Rust returned HTTP 400 for an invalid regex and the draft and regex focus survived. Separate injected save and classification failures retained editable samples or drafts. A delayed classification accepted one POST despite a second submit event. |
| Delete and cancel | The confirmation focused Keep rule and remained open on Escape. Keep rule sent zero DELETE requests and restored the row's More button. Confirm sent one DELETE, the next GET omitted the rule, and focus remained in the available rule controls as the removed row unmounted. |

## Layout and accessibility

- Browser captures covered Models, Pricing and Error Rules at 320, 768, 1024 and 1440 CSS pixels in light and dark. The page fit the viewport and the named table scroll regions accepted horizontal arrow keys when the tables overflowed. Long IDs, notes and classifier reasons stayed readable.
- At 320 × 460, price and rule footer actions fit inside the dialog, keyboard focus stayed inside the rule editor, and Escape dismissed both editors. The rule editor restored Add Rule focus.
- Scoped axe WCAG A/AA scans passed on the populated Pricing and Error Rules views in both themes after correcting tab and tester contrast and preserving the native definition-list semantics inside the live announcement.
- Verified empty model and price collections, zero/one/many price rows, delayed and stale rule reads, recoverable initial rules failure, partial provider reads, and independent tester access. Provider, API Keys, Routes, Gateway Keys, Models & Pricing and Error Rules mount outside the legacy wrapper. The remaining legacy selectors still serve the six Phase 3 views and notifications.

## ASVS v5.0.0 Level 1

Existing same-origin authentication and CSRF protected each page. An authenticated request missing CSRF returned 403 without writing a rule. Fresh and signed-out rule requests were denied with 401. Browser inspection confirmed that an angle-bracket note rendered as text. Invalid regex compilation used the existing bounded gateway parser and pending UI operations suppressed duplicates. No high or critical finding remained in the scoped checks.

The existing Rust pricing-parser/tier and embedded-200 classifier regressions each ran one passing test. Vite's existing bundle-size advisory was visible. Fixture credentials, browser profiles, SQLite volumes, containers and the temporary Docker network were removed after checking.
