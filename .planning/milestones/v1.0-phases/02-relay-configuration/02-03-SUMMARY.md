---
phase: 02-relay-configuration
plan: "03"
subsystem: ui
tags: [heroui, pricing, model-discovery, error-rules]
requires:
  - phase: 02-01
    provides: Shared HeroUI forms, tables, scroll regions and confirmations.
  - phase: 02-02
    provides: Migrated routing and gateway-key shell integration.
provides:
  - Full model and pricing cursor collections with search, scoped retry and complete price provenance.
  - LiteLLM and OpenRouter sync and tier-preserving manual price overrides.
  - Explicit and inherited error rules with scoped classification testing and activation.
affects: [03-observability-and-operations]
tech-stack:
  added: []
  patterns: [local HeroUI tabs, complete cursor snapshots, independently scoped feedback]
key-files:
  created: [.planning/phases/02-relay-configuration/02-03-BROWSER-EVIDENCE.md]
  modified: [web/src/App.tsx, web/src/index.css, web/src/pages/ModelsPricingPage.tsx, web/src/pages/ErrorRulesPage.tsx]
key-decisions:
  - Use theme foreground for catalog tab labels and tester field descriptions to preserve contrast in both modes.
  - Preserve saved pricing precision while applying the 0.0001 step to newly edited amounts.
requirements-completed: [CONF-06, CONF-07, CONF-08]
coverage:
  - id: D1
    description: Model search, availability, mappings and observed price resolution.
    requirement: CONF-06
    verification:
      - type: browser
        check: Chromium and gateway exercised both model pages, search, all five match states, scoped retry, and local keyboard tabs.
        status: pass
    human_judgment: false
  - id: D2
    description: Catalog tiers, price provenance, live source sync and manual override readback.
    requirement: CONF-07
    verification:
      - type: browser
        check: Chromium and gateway exercised both price pages, both live sources, and verified all six saved provenance fields.
        status: pass
    human_judgment: false
  - id: D3
    description: Explicit and inherited rules, lifecycle and classifier tester.
    requirement: CONF-08
    verification:
      - type: browser
        check: Chromium and gateway exercised scope, priorities, classifier adjacency, cooldown, CRUD, accessibility and access control.
        status: pass
    human_judgment: false
actuals:
  tokens: 22877
  tasks: 3
  commits: 3
commits: 3
plan_head_before: 739d59e37fa396de10c9bb7d9668eab61263f4ba
plan_head_after: 258256b39b5e7469c21a3f4e99bfaa2252adf7c4
duration: 36min
completed: 2026-12-10
status: complete
---

# Phase 02 Plan 03 — Models & Pricing and Error Rules Summary

**The relay console can inspect a complete model and price catalog, preserve tier provenance through overrides and sync, and manage explicit error rules alongside the gateway classifier.**

## Performance

- Duration 36 minutes, from 23:20 to 23:56 UTC on 2026-12-10.
- Three tasks and five files.

## Accomplishments

- Models and Pricing share an accessible local tab set at `#/models`. Both cursor loaders retain the last complete collection through later-page errors and expose scoped retry.
- Pricing shows catalog, saved override and effective base and tier rates. Manual writes use the existing override endpoint, preserve the saved tier, and reload complete persisted values.
- Error Rules shows explicit and inherited entries, supports scoped lifecycle actions, and keeps gateway classification feedback separate from changes to the rule collection.

## Task commits

1. `8d81713` implemented and verified the model catalog tracer.
2. `757f790` implemented the full resolution and pricing views and verified real sync and provenance.
3. `258256b` migrated Error Rules, applied accessibility fixes and recorded pair verification.

## Verification

- Frontend typecheck and build passed, with the existing Vite bundle-size advisory. Both targeted Rust regressions passed in Docker.
- The user's pre-approval applied after the tracer passed browser and automated acceptance. The final gateway verification also exercised both actual sync sources. LiteLLM saved 26 records and OpenRouter scanned 474 entries with zero applicable writes for the selected fixture.
- Chromium passed the operational checks, both themes at 320/768/1024/1440 CSS px, short dialog layout and keyboard behavior. Scoped axe checks passed on Pricing and Error Rules. The screenshots were captured during the disposable browser run. [Browser evidence](02-03-BROWSER-EVIDENCE.md)

## Deviations from Plan

- **[Rule 2] Contrast and semantic markup.** The final browser scan found low-contrast default tab and tester field text and a classifier live role that masked native definition-list semantics. Task 3 used the theme foreground and moved the live role to the definition list's wrapper.
- **[Rule 3] Verification environment.** Host Cargo was absent and the default sandbox shell failed to start. The executor used narrowly scoped shell escalation, Docker Cargo caches, and isolated Playwright Chromium. The final fixture reused the Dockerfile stages with explicit debug embedding after the release tracer proved the same asset path.

## Self-Check: PASSED

All changed files and the three task commits were verified in the pinned worktree.
