---
phase: 02-relay-configuration
plan: "01"
subsystem: ui
tags: [react, heroui, providers, api-keys, sqlite, browser]
requires:
  - phase: 01-design-foundation-sign-in-and-navigation
    provides: HeroUI shell and shared console compositions
provides:
  - HeroUI provider management and scoped connection, model and balance results
  - HeroUI upstream-key operations with persisted limit readback and per-key diagnostics
  - Reusable named table and More action compositions with measured overflow
affects: [02-02, 02-03]
tech-stack:
  added: []
  patterns:
    - Accessible table scroll regions with conditional hints
    - Abortable collection requests and resource-scoped operation guards
    - Gateway-confirmed nullable configuration readback
key-files:
  created:
    - .planning/phases/02-relay-configuration/02-01-BROWSER-EVIDENCE.md
  modified:
    - web/src/App.tsx
    - web/src/components/console-ui.tsx
    - web/src/lib/api.ts
    - web/src/pages/ProvidersPage.tsx
    - web/src/pages/ApiKeysPage.tsx
key-decisions:
  - Use the HeroUI theme's eclipse token for accent button text and foreground labels for readable table headers in both themes.
  - Display the persisted upstream concurrency cap when the gateway retains it after a blank edit.
requirements-completed: [CONF-01, CONF-02, CONF-03]
coverage:
  - id: D1
    description: Provider form, connection and row diagnostics, lifecycle and persisted readback
    requirement: CONF-01
    verification:
      - kind: automated_ui
        ref: 02-01-BROWSER-EVIDENCE.md#providers
        status: pass
    human_judgment: false
  - id: D2
    description: Provider model discovery and per-key balance results
    requirement: CONF-02
    verification:
      - kind: automated_ui
        ref: 02-01-BROWSER-EVIDENCE.md#providers
        status: pass
    human_judgment: false
  - id: D3
    description: Upstream-key CRUD, filters, persisted limits, diagnostics and protected inputs
    requirement: CONF-03
    verification:
      - kind: automated_ui
        ref: 02-01-BROWSER-EVIDENCE.md#api-keys
        status: pass
      - kind: integration
        ref: tests/integration.rs#test_admin_auth_csrf_ssrf_and_persistence
        status: pass
    human_judgment: false
actuals:
  tokens: 28599
  tasks: 3
  commits: 3
commits: 3
plan_head_before: 7c04dc723ee3f11df75a1d986cdd5fa2d0b0fa45
plan_head_after: c46f3abb28be3da3374b15337a00ad0d806483b2
duration: 30min
completed: 2026-12-10
status: complete
---

# Phase 02 Plan 01 — Providers and API Keys Summary

**Providers and upstream API keys use the HeroUI console with gateway-confirmed configuration changes, results attached to their rows, and tables that remain operable at 320 px.**

## Performance

- Started 2026-12-10T21:50:36Z and finished implementation 2026-12-10T22:20:23Z.
- Completed three tasks and changed six files before this summary.

## Accomplishments

- Provider operators can configure the existing options, run connection, model and balance diagnostics, toggle availability, and confirm deletion after reviewing its effect.
- Key operators can filter, add, edit, test, check balance, recheck exhausted keys, toggle status and confirm deletion. The browser confirmed blank-on-create null, explicit zero, null-on-edit preservation and retained numeric caps read back from the gateway.
- The shared table and action components provide measured overflow feedback, named scroll regions and accessible More labels. Obsolete requests abort and in-flight operations block conflicting submissions.

## Task Commits

1. `8ac48e4` traced provider creation through the HeroUI console and added the shared table and request primitives.
2. `f97e2a9` restored provider option parity, scoped diagnostics and lifecycle actions.
3. `c46f3ab` migrated upstream key management, improved contrast and recorded embedded gateway acceptance.

## Verification

- Frontend typecheck and build passed after each task. Vite reported its asset-size advisory.
- The current-source Dockerfile fixture passed authenticated browser exercise, readiness, fresh-session HTTP 401 and byte-for-byte embedded web asset parity. Browser coverage included both themes, 320/768/1024/1440 CSS px, local keyboard and touch scroll, dialog focus, retries and persisted readback. Desktop zoom used equivalent device metrics and narrow viewport plus browser pinch zoom.
- The existing Rust auth, CSRF, SSRF and persistence integration test passed in the Rust 1.100.1 Docker environment.
- Scoped axe checks found no WCAG A/AA violations on the final populated views in either theme. Broader assistive-technology assessment was outside this browser run.
- The redacted [browser evidence](02-01-BROWSER-EVIDENCE.md) records the cases and ASVS Level 1 scope.

## Deviations from Plan

- **[Rule 2] Contrast.** Browser axe checks found insufficient contrast on the default primary action labels and light table headers. Task 3 kept the default accent and supplied the existing theme's eclipse foreground for primary actions. It increased text contrast in the affected shared headings, descriptions and hint. The final axe scans passed.
- **[Rule 3] Verification environment.** The runner has no host Cargo and its ordinary shell sandbox fails at startup. The executor used scoped escalated shell calls, Docker with its cached Rust toolchain and a private fixture, and local Playwright with disposable Chromium contexts for redacted browser automation.

## Self-Check: PASSED
