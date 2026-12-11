# Phase 02 Review Disposition

| Finding | Severity | Disposition | Source |
| --- | --- | --- | --- |
| CR-01 | critical | deferred | The gateway retains a prior numeric cap when the update sends null. The phase explicitly requires showing that retained value and preserving the existing endpoint. Clearing it requires a presence-aware Rust API change. |
| CR-02 | critical | deferred | The existing pricing endpoint replaces base and tier overrides together. A base-only atomic update or a precondition for concurrent edits requires a gateway API change. |
| CR-03 | critical | deferred | The existing rule endpoint takes a full replacement. Protecting independent rule edits during a toggle requires an enabled-only update or version check on the gateway. |
| CR-04 | critical | fixed | Provider saves omit untouched header and model maps. Chromium verified an unrelated name edit retained an empty header value and a model-map key containing an equals sign. Changed maps still use the existing line syntax. |
| CR-05 | critical | fixed | Route edits preserve the original pattern array when the pattern field is untouched. Chromium verified a name edit retained a stored pattern containing a literal comma. Changed patterns still use the existing comma or newline syntax. |
| CR-06 | critical | fixed | The Models search uses the same case-insensitive substring filter whether a row exactly matches the query. Model identifiers retain their original spelling. |
| WR-01 | warning | fixed | The affected views remove the record after a successful DELETE before loading the remaining rows. Chromium confirmed the route disappeared with a simulated HTTP 503 on refresh. |
| WR-02 | warning | fixed | The shared confirmation clears the previous submission error when a close is allowed. |
| WR-03 | warning | fixed | Idle confirmations accept Escape while backdrop interaction stays disabled. Pending confirmation guards both dismissal methods. Chromium verified Escape returned focus to the route's opener and preserved the route. |
| WR-04 | warning | fixed | Provider and upstream-key forms use the shared modal footer for external submit and cancel controls. Chromium verified the provider footer controls fit at 320 × 480 CSS px and submit the correct form. |
| WR-05 | warning | fixed | Provider numeric inputs declare the existing gateway bounds. A browser cannot submit an out-of-range value from a visible numeric field. |

The advisory UI review covered the source and recorded browser evidence. Follow-up edits restored the shared page title and description scale, added touch sizing for the catalog tabs and supplied route reorder tooltips and boundary guidance. The original audit records its remaining observations. [UI review](02-UI-REVIEW.md)
