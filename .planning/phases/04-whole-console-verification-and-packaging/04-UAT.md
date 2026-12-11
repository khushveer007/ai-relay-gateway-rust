---
status: testing
phase: 04-whole-console-verification-and-packaging
source:
  - 04-01-SUMMARY.md
  - 04-02-SUMMARY.md
  - 04-03-SUMMARY.md
started: 2026-12-11T16:17:41Z
updated: 2026-12-11T16:17:41Z
---

## Current Test
<!-- OVERWRITE each test - shows where we are -->

number: 1
name: Toast behavior and legacy UI cleanup
expected: |
  In the console, status toasts remain visible for about 4.2 seconds, keep the five newest messages, announce through one polite status region, and provide a Dismiss notification button. The retired UI module and legacy dependencies are absent, and the existing console views continue to work.
awaiting: user response

## Tests

### 1. Toast behavior and legacy UI cleanup
expected: In the console, status toasts retain their timing, polite announcement, five-message limit, and dismiss action, while the retired UI module and legacy dependencies are absent.
result: pending

### 2. Responsive console and accessibility
expected: The sign-in page and all 12 authenticated views remain usable at 320px, 768px, and 1440px in light and dark themes, with no unintended horizontal overflow and no reported accessibility violations.
result: pending

### 3. Operator workflows against the gateway
expected: Sign-in, session expiry, provider and key management, routes, models and pricing, error rules, settings persistence, backup and restore, maintenance, and live-log reconnect workflows behave correctly against a fresh embedded gateway database.
result: pending

### 4. Native gateway packaging smoke test
expected: A clean native release binary boots with a disposable database, serves the embedded console and same-origin assets, accepts admin login, reports an authenticated session, and exposes the authenticated event stream without leaking credentials.
result: pending

### 5. Docker amd64 packaging smoke test
expected: The linux/amd64 runtime image serves its own embedded frontend assets, SPA routes, same-origin admin API, authenticated session, and event stream, with the smoke test completing without credential leakage.
result: pending

### 6. Arm64 release packaging
expected: The GitHub Actions release matrix proves that a Phase 4 revision builds and packages the linux/arm64 artifact successfully.
result: pending

### 7. Visual parity and source cleanliness
expected: The shared console contract remains intact across the 12 views, backend and route baselines remain unchanged, and no imports or dependencies remain for the retired legacy UI layer.
result: pending

## Summary

total: 7
passed: 0
issues: 0
pending: 7
skipped: 0
blocked: 0

## Gaps

[none yet]
