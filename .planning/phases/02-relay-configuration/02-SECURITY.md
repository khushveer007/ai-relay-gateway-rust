---
phase: "02"
slug: relay-configuration
status: verified
threats_open: 0
asvs_level: 1
register_authored_at_plan_time: true
created: "2026-12-11"
---

# Phase 02 Security

## Trust boundaries

| Boundary | Data and controls |
| --- | --- |
| Browser to gateway | The existing authenticated, same-origin client and CSRF checks protect configuration mutations. |
| Gateway and upstream responses to browser | React renders identifiers, results and errors as text. Read and write guards scope pending results to the operation. |
| Browser forms and clipboard | Upstream key entry and the one-time client key result use disposable values in the browser evidence. |

## Threat register

| Threat ID | Severity | Disposition | Evidence | Status |
| --- | --- | --- | --- | --- |
| T-02-01 | medium | mitigate | Typed provider and key calls use the existing client and saved DTO readback. | closed |
| T-02-02 | high | mitigate | Successful entry clears the secret draft. Key rows display aliases and hints, and the fixture checked the post-submit DOM for plaintext. | closed |
| T-02-03 | medium | mitigate | Abort controllers scope safe reads, and row and form operation guards prevent duplicate requests. | closed |
| T-02-05 | medium | mitigate | Route creation and editing persist the de-duplicated ordered provider IDs. Relay requests verified binding, pattern and default precedence. | closed |
| T-02-06 | high | mitigate | The browser checked CSRF rejection, explicit revocation and relay authentication after disable, enable and revoke. | closed |
| T-02-07 | high | mitigate | The create response supplies the sole secret reveal. Dismissal, navigation and reload clear the result, and list readback exposes only the key prefix. | closed |
| T-02-08 | medium | mitigate | Route and key writes use single-flight guards. Relay checks used a disposable local fixture. | closed |
| T-02-09 | high | mitigate | Overrides use the CSRF client. Readback verified bounds, zero and inherited inputs, and the existing saved tier. | closed |
| T-02-10 | medium | mitigate | The classifier uses scope 0 for global tests while the editor persists null. Inherited rows are read-only, and saved rule order and status boundaries were verified. | closed |
| T-02-11 | medium | mitigate | Model IDs and classifier results use React text and scoped error feedback. Browser artifacts contain redacted fixture data. | closed |
| T-02-12 | medium | mitigate | Pricing sync, price writes and classifier operations suppress duplicate submissions and retain results through scoped failures. | closed |
| T-02-SC | low | accept | All three plans use the existing lockfile and dependencies. The phase's committed diff contains no manifest or lockfile edits. | closed |

The planned T-02-SC entries describe the same dependency risk and use one register row.

## Accepted risks

The plans accept T-02-SC at low severity for the existing locked packages. The audit recorded no additional acceptance.

## Audit trail

| Date | Registered threats | Closed | Open at high or critical |
| --- | --- | --- | --- |
| 2026-12-11 | 12 | 12 | 0 |

Evidence comes from the same-origin client, shared confirmation controls, six view implementations and the real-gateway reports. [Providers and API Keys](02-01-BROWSER-EVIDENCE.md) · [Routes and Gateway Keys](02-02-BROWSER-EVIDENCE.md) · [Models & Pricing and Error Rules](02-03-BROWSER-EVIDENCE.md)
