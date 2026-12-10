---
phase: 01-design-foundation-sign-in-and-navigation
plan: "02"
subsystem: ui
tags: [heroui, react, tailwind, theme, accessible-components]
requires:
  - phase: 01-01
    provides: Approved HeroUI design contract and verified guide
provides:
  - Approved HeroUI v3.2.9 dependency pair and verified lockfile
  - Semantic theme bootstrap and shared HeroUI console compositions
affects: [01-03, phase-02, phase-03]
actuals:
  tokens: 14700
  tasks: 3
  commits: 2
tech-stack:
  added: ["@heroui/react@3.2.9", "@heroui/styles@3.2.9"]
  patterns:
    - One document root owns light and dark theme selection
    - Typed shared data, form, feedback, menu, and overlay compositions
key-files:
  created: [web/src/components/console-ui.tsx, 01-02-SUMMARY.md]
  modified: [web/package.json, web/package-lock.json, web/index.html, web/src/index.css, web/src/components/ui.tsx]
key-decisions:
  - "User approved the exact @heroui/react and @heroui/styles v3.2.9 registry artifacts and their SHA-512 values before installation."
  - "The existing legacy primitives remain available under an explicit view and notification scope."
requirements-completed: [DESIGN-02, DESIGN-03, SHELL-03]
coverage:
  - id: D1
    description: Exact approved HeroUI packages are installed with stable peer resolution
    requirement: DESIGN-02
    verification:
      - kind: other
        ref: "Manifest/lock assertions and npm ls @heroui/react @heroui/styles react react-dom tailwindcss react-aria react-aria-components @internationalized/date"
        status: pass
      - kind: other
        ref: "npm ci --ignore-scripts; downloaded registry tarballs match both approved SHA-512 integrities"
        status: pass
    human_judgment: false
  - id: D2
    description: Default theme bootstrap and shared HeroUI compositions render across required states
    requirement: DESIGN-03
    verification:
      - kind: automated_ui
        ref: "01-02-SUMMARY.md browser evidence SHARED-DATA-01 through SHARED-THEME-01 on the temporary production component preview"
        status: pass
    human_judgment: true
    rationale: "Rendered WCAG contrast and final sign-in/shell integration remain part of 01-03 embedded-gateway acceptance."
duration: 22min
completed: 2026-12-10
status: complete
---

# Phase 01 Plan 02 Summary

HeroUI v3.2.9 is installed with a verified peer graph, a prepaint root theme selection, and reusable accessible console compositions.

## Performance

- **Duration:** 22 minutes
- **Tasks:** 3
- **Files modified:** 7

## Accomplishments

- The blocking checkpoint approved `@heroui/react@3.2.9` and `@heroui/styles@3.2.9` before install. The registry SHA-512 values and lockfile values match exactly.
- The npm lock retains React and ReactDOM `19.3.1`, Tailwind `4.3.5`, Vite `6.4.6`, React Aria `3.54.0`, React Aria Components `1.23.0`, and Internationalized Date `3.12.4`. Each React, ReactDOM and Tailwind installation is deduplicated.
- The HTML head resolves only valid `gw_theme` values before paint and applies the matching `data-theme`, `.dark` and `.light` root state. Explicit theme changes persist when storage is available and continue in memory if writes fail.
- Shared compositions cover page headings, theme actions, labeled busy and error feedback, accessible data tables, forms, dropdown actions, modal details, and destructive confirmation. Existing legacy exports continue to serve the 12 unmigrated views.

## Package approval and installed metadata

The user explicitly approved both exact releases after reviewing the provenance packet. The package legitimacy gate classified both as `SUS (too-new)`. Registry metadata pointed to `github.com/heroui-inc/heroui`, reported no install lifecycle scripts, and the downloaded release tarballs matched these values.

| Package | Version | Published | Reviewed registry SHA-512 | Observed lock SHA-512 |
|---|---:|---|---|---|
| `@heroui/react` | `3.2.9` | `2026-12-08T13:11:35.510Z` | `sha512-VNsZQaLj8k8hF14hjiwU6+n5VD97wYOV09Z4VohVRR8RAPGSVu6wy1Ux/vjvB08si4J44BC0olkox4FPbCw1hA==` | `sha512-VNsZQaLj8k8hF14hjiwU6+n5VD97wYOV09Z4VohVRR8RAPGSVu6wy1Ux/vjvB08si4J44BC0olkox4FPbCw1hA==` |
| `@heroui/styles` | `3.2.9` | `2026-12-08T13:13:30.029Z` | `sha512-I7ZCsPuKj/8YansEWbssP2h6ta9YKUSXOiP5CIXjwcYTvcmMMXdI6cprwzyxquV6VdzgQR92+4NI5GMEo4v3Rg==` | `sha512-I7ZCsPuKj/8YansEWbssP2h6ta9YKUSXOiP5CIXjwcYTvcmMMXdI6cprwzyxquV6VdzgQR92+4NI5GMEo4v3Rg==` |

`npm ci --ignore-scripts`, the lock assertions, and `npm ls` passed. The release exports native `Alert`, `AlertDialog`, `Button`, `Description`, `Drawer`, `Dropdown`, `FieldError`, `Form`, `Input`, `Label`, `Modal`, `Skeleton`, `Spinner`, `Surface`, `Table`, `TextField`, and `Tooltip` APIs. The packaged stylesheet declares the documented theme/base/components/utilities layers and default light/dark semantic tokens.

## Shared browser evidence

The temporary fixture used Chrome `158.0.0.0` on Linux, the production `index.css`, exact exports from `web/src/components/console-ui.tsx`, HeroUI portals, deterministic non-secret rows, and a root using the production theme attributes. Browser zoom remained `1x`; the preview tool did not expose a browser zoom control. The evidence below uses 320×760 and 1280×800 CSS pixel viewports. No credentials or gateway data were present.

| Case | Production export and scenario | Mode, viewport, overlay | Expected and observed result |
|---|---|---|---|
| SHARED-DATA-01 | `ConsoleDataRegion`: loading, no records, no filter matches, one row with a numeric zero, three populated rows, partial data, stale refresh, and first-load error | Dark, 1280×800 and 320×760; no overlay | Loading retained named column headers and row geometry. Empty and filtered-empty used different copy. One and many rows retained actual values, including `0`. Partial and stale states retained the last successful row. First-load failure showed retry and no grid. At 320px, document width stayed 320px and the named keyboard-scroll region remained available. |
| SHARED-FORM-01 | `ConsoleForm` and `ConsoleTextField`: blank nullable number, explicit `0`, pending and disabled states, labeled guidance | Dark, 320×760 and 1280×800; no overlay | The controlled input kept blank distinct from `0`. Pending showed “Saving fixture…” and disabled the fieldset and submit control, preventing a second submit. Disabled reasons remained visible. The field had a programmatic label and linked description. |
| SHARED-OVERLAY-01 | `ConsoleModal`, `ConsoleConfirmDialog`: long editable details, long content, rejected confirmation | Dark, 320×760 and 1280×800; dialog open and closed | Modal content scrolled within its viewport while the heading and close action remained available. Escape closed the modal and restored focus to its opener. The destructive dialog named the target and effect, required explicit Cancel or Revoke, blocked backdrop/Escape dismissal, and retained the failed result with the overlay open. |
| SHARED-PAGE-01 | `ConsolePageHeader`, `ConsoleFeedback`, `ConsoleActionsMenu`: wrapping heading, status, retry, native menu | Dark, 320×760 and 1280×800; menu open and closed | The page exposed one h1, the action menu opened by keyboard and pointer, and menu actions were named. Busy, partial, stale, and error feedback remained textual and persistent. Narrow layout wrapped controls without page-level overflow at 1x. |
| SHARED-THEME-01 | `ThemeCommand`: first-use system mode, invalid preference, explicit light/dark selection, blocked storage write | Light and dark, 320×760 and 1280×800; no overlay | The prepaint root followed system light and dark when the stored value was invalid. Explicit switching updated `data-theme`, root mode classes, semantic canvas and the action name. Storage access failure did not prevent switching. |

### Reproduction fixture

The scratch entry was `/tmp/phase01-shared-ui-scratch/preview.html` at `http://localhost:4173/preview.html`. It imported `src/components/console-ui.tsx` and production `src/index.css`, mounted deterministic data (`Primary: 0`, a long secondary row, and a fallback row), and used `document.body` as the React Aria portal context under the themed root. It ran with `npm run dev -- --host 127.0.0.1 --port 4173 --strictPort` from `/tmp/phase01-shared-ui-scratch`. Recreate it by copying `web/package.json`, `web/vite.config.ts`, `web/src/index.css`, and `web/src/components/console-ui.tsx`, linking or installing `web/node_modules`, and adding an entry that mounts the same exported components. The scratch copy is temporary and is removed after 01-03 completes.

## Verification

- `PHASE01_HEROUI_REACT_INTEGRITY` and `PHASE01_HEROUI_STYLES_INTEGRITY` were exported from the approved values during lock generation. Manifest, lock integrity, peer version, single-resolution, and installed-tree checks passed.
- `npm --prefix web ci --ignore-scripts`, `npm --prefix web run typecheck`, and `npm --prefix web run build` passed.
- The local preview loaded package JavaScript and the HeroUI/Tailwind stylesheet without failed network requests. The temporary component preview emitted warnings during an earlier Fast Refresh while the overlay fixture was being changed. A fresh page load and the revised native trigger paths rendered the dialog correctly.
- Preliminary ASVS v5.0.0 Level 1 review found no high or critical issue in the dependency integrity, theme selection, shared status, form, or overlay paths. A full V1–V3/V6–V8/V14/V16 review and the real gateway/browser cases belong to 01-03.

## Issues Encountered

- The host blocked browser startup through AppArmor until the provided `t3 browser setup` command loaded its profile. Browser automation then worked.
- Docker requires the host's privileged Docker socket. The private runtime image is building for the isolated 01-03 acceptance fixture. It is not published.
- The frontend build reports an existing Rollup chunk-size advisory for the main JavaScript chunk. TypeScript and production compilation pass.

## Handoff

Plan 01-03 can use `ThemeCommand`, `ConsolePageHeader`, `ConsoleFeedback`, `ConsoleDataRegion`, `ConsoleForm`, `ConsoleTextField`, `ConsoleModal`, `ConsoleConfirmDialog`, and `ConsoleActionsMenu`. Its acceptance must rerun shell and theme cases on current embedded assets and record browser zoom, focus, contrast, and gateway behavior.

---
*Phase: 01-design-foundation-sign-in-and-navigation*
*Completed: 2026-12-10*
