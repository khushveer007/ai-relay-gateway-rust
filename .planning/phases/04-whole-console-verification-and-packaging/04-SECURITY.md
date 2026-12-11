---
phase: "04"
slug: "whole-console-verification-and-packaging"
status: verified
threats_open: 0
asvs_level: 1
created: "2026-12-11"
---

# Phase 04 — Security

> Per-phase security contract: threat register, accepted risks, and audit trail.

## Trust Boundaries

| Boundary | Description | Data Crossing |
|----------|-------------|---------------|
| Browser test harness → gateway | Disposable Playwright and smoke-test clients exercise the embedded admin console | Credentials, CSRF values, session cookies, screenshots, and test data |
| Gateway → local mock upstream | Browser workflow fixtures send relay traffic to a disposable local mock | Test prompts, model responses, and upstream configuration |
| Repository → release workflow | Packaging evidence and source changes are consumed by GitHub Actions | Build source, dependencies, and release artifacts |

## Threat Register

| Threat ID | Category | Component | Severity | Disposition | Mitigation | Status |
|-----------|----------|-----------|----------|-------------|------------|--------|
| T-04-01 | Information disclosure | Smoke and browser evidence | high | mitigate | Environment-provided secrets, temporary cookie jars, masked screenshots, and credential scans in `scripts/smoke-console.sh`, `web/playwright.config.ts`, `web/e2e/console.spec.ts`, and phase evidence | closed |
| T-04-02 | Spoofing / session boundary | Gateway admin workflows | high | mitigate | Login, CSRF, authenticated session, expiry, and SSE boundaries exercised by native smoke and Playwright workflows | closed |
| T-04-03 | SSRF / unsafe upstream scope | Browser mock upstream fixture | medium | mitigate | `ALLOW_PRIVATE_UPSTREAMS=true` is scoped to disposable local mock-upstream tests | closed |
| T-04-04 | Supply-chain / release integrity | Packaging and release process | high | mitigate | Release publication remains GitHub Actions-only and packaging evidence records no local publishing | closed |

*Status: open · closed · open — below high threshold (non-blocking)*
*Severity: critical > high > medium > low — only open threats at or above workflow.security_block_on count toward threats_open*
*Disposition: mitigate (implementation required) · accept (documented risk) · transfer (third-party)*

## Accepted Risks Log

No accepted risks.

## Security Audit Trail

| Audit Date | Threats Total | Closed | Open | Run By |
|------------|---------------|--------|------|--------|
| 2026-12-11 | 4 | 4 | 0 | gsd-security-auditor |

## Sign-Off

- [x] All threats have a disposition (mitigate / accept / transfer)
- [x] Accepted risks documented in Accepted Risks Log
- [x] `threats_open: 0` confirmed
- [x] `status: verified` set in frontmatter

**Approval:** verified 2026-12-11
