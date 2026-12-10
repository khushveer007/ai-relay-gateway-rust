---
phase: 01-design-foundation-sign-in-and-navigation
status: verified
threats_open: 0
asvs_level: 1
---

# Phase 01 Security Review

| Threat | Evidence reviewed |
|---|---|
| T-01-01, T-01-02 | Verified guide digest, committed approval and immutable upstream provenance in the Wave 1 summary. |
| T-01-SC | Explicit approval, registry archive integrity and matching npm lock entries in the Wave 2 summary. |
| T-01-03, T-01-04 | Theme selection accepts two values. Shared status, field errors and data render as React text. |
| T-01-05, T-01-08 | Fresh unauthenticated session returned 401. Real protected expiry and logout cleared the authenticated shell. Request generation and stream callbacks were reviewed in the client. |
| T-01-06 | Existing Rust regression and browser create/edit exercised cookie and CSRF handling. Logout owns its pending operation through settlement. |
| T-01-07 | Session token handling stays server-side and CSRF stays in memory. The retained evidence omits credential values. One diagnostic captured a disposable key, which was invalidated with the fixture database. |
| T-01-09 | Real stream reconnection and teardown passed. Browser throttling and delayed-response evidence remain pending. |

The ASVS Level 1 review covered the changed frontend and the existing authenticated gateway boundary exercised by this phase. The fixture used loopback HTTP with Secure cookies disabled for the run.
