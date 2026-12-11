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
| GitHub Actions and GHCR → smoke host | The retained release package and pinned image are verified before use | Release revision, checksum, digest, and runtime image |

## Threat Register

| Threat ID | Category | Component | Severity | Disposition | Mitigation | Status |
|-----------|----------|-----------|----------|-------------|------------|--------|
| T-04-01 | Information disclosure | Smoke and browser evidence | high | mitigate | Environment-provided secrets, temporary cookie jars, masked screenshots, and credential scans in `scripts/smoke-console.sh`, `web/playwright.config.ts`, `web/e2e/console.spec.ts`, and phase evidence. The Playwright JSON reporter redacts `ADMIN_PASSWORD` before being written | closed |
| T-04-02 | Spoofing / session boundary | Gateway admin workflows | high | mitigate | Login, CSRF, authenticated session, expiry, and SSE boundaries exercised by native smoke and Playwright workflows | closed |
| T-04-03 | SSRF / unsafe upstream scope | Browser mock upstream fixture | medium | mitigate | `ALLOW_PRIVATE_UPSTREAMS=true` is scoped to disposable local mock-upstream tests | closed |
| T-04-04 | Supply-chain / release integrity | Packaging and release process | high | mitigate | Release publication remains GitHub Actions-only and packaging evidence records no local publishing | closed |
| T-04-05 | Tampering | Release evidence | high | mitigate | Matched the Prepare SHA and source tree, verified both arm64 job outcomes, checked the binary checksum and ELF machine, and matched the pulled digest and OCI revision label | closed |
| T-04-06 | Information disclosure | Arm64 runtime smoke | high | mitigate | Used a loopback port, disposable SQLite volume, and environment-only credentials. Exact-value scans of the smoke and gateway logs passed before evidence was recorded | closed |
| T-04-07 | Integrity | Release state | high | mitigate | Verified retained artifacts from the existing run with no new release trigger, ref change, or publication | closed |
| T-04-SC | Tampering | Dependency supply chain | low | accept | Used the retained Actions artifacts and the Ubuntu-provided QEMU interpreter for the smoke harness | closed |

*Status: open · closed · open — below high threshold (non-blocking)*
*Severity: critical > high > medium > low — only open threats at or above workflow.security_block_on count toward threats_open*
*Disposition: mitigate (implementation required) · accept (documented risk) · transfer (third-party)*

## Accepted Risks Log

T-04-SC records the plan's accepted low-severity dependency supply-chain risk. The smoke harness used an Ubuntu package for the read-only QEMU interpreter mount.

## Security Audit Trail

| Audit Date | Threats Total | Closed | Open | Run By |
|------------|---------------|--------|------|--------|
| 2026-12-11 | 4 | 4 | 0 | gsd-security-auditor |
| 2026-12-11 | 8 | 8 | 0 | Arm64 gap closure review |

## Sign-Off

- [x] All threats have a disposition (mitigate / accept / transfer)
- [x] Accepted risks documented in Accepted Risks Log
- [x] `threats_open: 0` confirmed
- [x] `status: verified` set in frontmatter

**Approval:** verified 2026-12-11
