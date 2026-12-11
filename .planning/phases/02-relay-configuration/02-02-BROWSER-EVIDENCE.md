# Routes and Gateway Keys browser evidence

Verified on 2026-12-10 in Chromium 159.0.8154.6 against the current checkout built by the existing Dockerfile. The gateway listened on host loopback, used disposable SQLite and credentials, and reached a mock upstream only on a temporary Docker network. Browser checks used fresh isolated contexts. The embedded index and all four linked JS and CSS assets matched the Docker web-builder output byte for byte. Readiness returned HTTP 200. Fresh requests to the admin session, routes and gateway-key endpoints returned HTTP 401.

## Routes

| Case | Observed outcome |
| --- | --- |
| Create and inspect | The route editor opened by keyboard at position 10 with blank patterns. One attached provider left the add choices and had both boundary moves disabled. POST returned 201. The admin list read back the exact name, position, patterns and provider ID. The flat route section displayed the saved order and returned focus to Add Route. |
| Edit and reorder | Two providers were added to an existing one-provider chain. Space moved an adjacent provider up and down. At the boundary, focus moved to the available reverse action. A disabled provider was identified and removed from the draft. Before submission, GET retained the old chain. After PUT 200, GET returned the exact two-provider order with position 5 and three patterns parsed across a comma and a newline. The lower-position route appeared before the other route matching the same glob. |
| Restrictions, cancel and delete | The default route displayed its catch-all state, hid the pattern editor and exposed no Delete action. A blank-pattern custom route displayed Explicit key binding only. Keep route sent zero DELETE requests and restored focus. Explicit deletion returned HTTP 200, removed the route from GET and returned focus to Add Route. |
| Data and failure states | Initial default route had an empty chain and the editor had no provider choices. A browser-intercepted successful empty list showed No routes configured. A provider read failure retained route sections with unavailable provider status, and Retry providers restored names. An intercepted save failure kept the draft. A delayed save accepted one PUT despite a second submit event. An intercepted post-save refresh failure retained the previous position and Retry routes displayed the saved position. |

### Relay readback

| Fixture request | Gateway status and upstream marker |
| --- | --- |
| Explicitly bound key with an overlapping model | HTTP 200, `bound`. |
| Automatic key with the same model | HTTP 200, `pattern`. The earlier matching route won. The upstream recorded `failing` returning HTTP 503 immediately before `pattern` returned HTTP 200. |
| Automatic key with an unmatched model | HTTP 200, `fallback` from the default route. |
| Automatic key with the overlapping model after deleting the earlier route | HTTP 200, `later` from the remaining match. |

## Gateway Keys

| Case | Observed outcome |
| --- | --- |
| Loading, empty and examples | The loading label and column structure preceded the empty table. All three example sections stayed visible. Clipboard checks matched the Claude Code / Anthropic SDK variables, Codex Responses configuration, and OpenAI SDK / OpenCode variables. Outside the create result, all three used the labeled example key. |
| Validation, pending and failure | An empty name and a value of 0 in an optional limit focused the relevant invalid field. The limit minimum was 1. An intercepted create failure retained the name and values. A delayed request kept the editor open on Escape and accepted one POST despite a second submit event. |
| Create, copy and dismiss | The automatic and bound keys were issued by HTTP 201. Copy Key reported success, and the clipboard values authenticated real relay calls. Each snippet used the same credential while its creation result was open. Done restored Create Gateway Key focus. Hash navigation and reload discarded the second reveal. Browser storage and the rendered page after dismissal contained no plaintext credential. List readback exposed each prefix without a key or key hash. |
| Limits, binding and last use | The automatic row read back null route, rate and concurrency with unlimited labels. The bound row read back its existing route ID and numeric limits of 1 and 1. Both started with absent last use. After relay calls, the gateway persisted last-use timestamps and the browser displayed them. Editing saved 13 RPM and concurrency 7, and clearing the fields persisted null. |
| Partial and stale readback | A browser-intercepted routes failure preserved the key rows and showed the bound route ID and a scoped retry. Editing still showed the earlier route ID. A failed refresh after a PUT retained prior rows until Retry recovered the saved limits and status. |
| Disable, enable and revoke | Disabling the working bound key led to relay HTTP 401. Re-enabling it restored HTTP 200. Keyboard activation of the row-specific More menu opened Revoke gateway key? with Keep key focused. Escape left the confirmation open. Keep key restored More focus, sent zero DELETE requests and preserved relay HTTP 200. Confirmation sent one DELETE, removed the row, restored focus to Create Gateway Key and led to relay HTTP 401. |

## Layout and accessibility

- Both views fit 320, 768, 1024 and 1440 CSS px in light and dark. Dialog footer actions stayed inside the 320 × 460 viewport. The browser verified Escape dismissal and focus return for both editors, and inspected a long provider name, long pattern, long key name and all three code examples.
- At 320 px, the named key table scroll region accepted keyboard and touch scrolling. The overflow hint matched measured width. Keyboard navigation entered the final action cell, reached Edit and More, and opened the row menu. Touch added no persistent route change when the reordered draft was canceled.
- Scoped axe checks reported zero WCAG A/AA findings in the final populated views in both themes. The run used Chromium touch emulation and automated accessibility checks.

## ASVS v5.0.0 Level 1

| Scope | Evidence |
| --- | --- |
| Browser, session and access control | The same-origin admin client retained existing authorization and CSRF protection. A session-authenticated mutation missing CSRF returned HTTP 403 and created no record. After signing out, key readback returned HTTP 401. Explicit confirmation protected revocation, and ordinary relay authentication reflected disable and revoke. |
| Validation and resource bounds | Field bounds and scoped error states retained non-secret drafts. Single-flight guards held during delayed submissions. The existing Rust routing precedence and unknown-field preservation integration regression passed in the Rust 1.100.1 container. |
| Encoding and sensitive data | The browser displayed a key name containing angle brackets as text. Plaintext was visible only in the open creation result. The copy action wrote to the disposable browser clipboard, and the harness used the copied value in memory for relay authentication. This report records statuses, fixture markers and field semantics without any credential material. |

No high or critical finding remained in the scoped review.

## Review follow-up

Chromium at 320 × 480 CSS px saved an unrelated name change and read back the original route glob containing a literal comma. Escape dismissed the idle destructive dialog, restored opener focus and preserved the route. After explicit confirmation, the row disappeared even when the follow-up GET returned a simulated HTTP 503. This follow-up supersedes the earlier idle Escape observation. Pending confirmation and backdrop dismissal remain blocked.
