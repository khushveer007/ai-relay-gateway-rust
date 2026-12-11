# Phase 4: Whole-Console Verification and Packaging - Discussion Log

> **Audit trail only.** Do not use as input to planning, research, or execution agents.
> Decisions are captured in CONTEXT.md — this log preserves the alternatives considered.

**Date:** 2026-12-11
**Phase:** 4-Whole-Console Verification and Packaging
**Areas discussed:** Toast migration, Browser/a11y tooling, Docker multi-arch check, Evidence matrix depth

---

The user asked "What do you think?" at area selection. Claude proposed recommendations for all four areas, and the user selected "Lock all as proposed".

## Confirmation

| Option | Description | Selected |
|--------|-------------|----------|
| Lock all as proposed | Write CONTEXT.md with the four recommendations; CI browser runs deferred | ✓ |
| Adjust some | Focused follow-ups on chosen areas | |
| Add CI browser job | Also run Playwright/axe in CI this phase | |

## Recommendations accepted

- **Toast migration:** HeroUI native toast; delete ui.tsx, clsx, tailwind-merge, and legacy CSS. Fallback is a minimal provider in console-ui.
- **Browser/a11y tooling:** committed Playwright + axe spec, run locally, not in CI. Manual checks are written up.
- **Docker:** native amd64 local build and smoke test after fixing socket access. arm64 is covered by the release workflow. No local publishing.
- **Evidence:** 320/768/1440 widths, Orca, about 78 redacted screenshots, written interaction table, affected-only reruns.

## Claude's Discretion

Spec layout, script names, and evidence document structure.

## Deferred Ideas

- CI browser suite with a seeded gateway
- CI buildx multi-arch Docker job
