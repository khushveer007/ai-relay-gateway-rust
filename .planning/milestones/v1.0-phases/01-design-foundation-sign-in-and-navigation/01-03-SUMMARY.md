---
phase: 01-design-foundation-sign-in-and-navigation
plan: "03"
subsystem: ui
tags: [heroui, authentication, navigation, sse]
requires:
  - phase: 01-02
    provides: Approved HeroUI packages, shared components and root theme
provides: [HeroUI sign-in and responsive navigation, Real gateway browser evidence]
affects: [phase-02, phase-03]
tech-stack:
  added: []
  patterns: [Native hash links, Session-scoped unauthorized handling and event stream]
key-files:
  created: [web/src/routes.tsx, 01-BROWSER-EVIDENCE.md]
  modified: [web/src/App.tsx, web/src/lib/api.ts, web/src/index.css]
key-decisions:
  - The document root remains the theme owner across authentication transitions.
requirements-completed: [DESIGN-02, DESIGN-03, SHELL-01, SHELL-02, SHELL-03]
completed: 2026-12-10
status: complete
---

# Phase 01 Plan 03 Summary

The console now uses HeroUI for sign-in and navigation, with a shared route catalog, a responsive drawer, and session-scoped live updates.

## Implementation

- Validates the existing session, login and logout responses before applying them. Keeps CSRF in memory and scopes protected 401 handling and live events to the current session.
- Preserves all 12 page mounts, existing hash spellings, native history, skip focus and the Overview and Live Logs inputs.
- Adds session retry, password feedback, sign-out and expiry notices, and drawer focus restoration. Keeps the selected theme across authentication transitions.
- Keeps page rendering in App and route metadata in the catalog. The plan proposed specific names for extracted components and the route renderer.

## Task commits

| Commit | Work |
|---|---|
| `ac4f753` | HeroUI sign-in, responsive navigation and session ownership |
| `214ec9c` | Contrast corrections, mobile current indicators and logout ownership |

## Verification

Frontend typecheck and production build passed. The targeted Rust auth, CSRF, SSRF and persistence regression passed. The isolated gateway served byte-identical production assets. Browser checks covered valid and invalid sign-in, sign-out, short-session expiry, all 12 routes through three navigation paths, both drawer openers, theme switching, Gateway Key create/edit, and a real relay log. Final axe-core checks passed on the sign-in, mobile Providers shell and drawer in both modes. The evidence records outstanding manual and failure-path checks. [Browser evidence](01-BROWSER-EVIDENCE.md)
