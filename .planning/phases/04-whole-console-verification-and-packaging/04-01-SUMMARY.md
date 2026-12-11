---
phase: 04-whole-console-verification-and-packaging
plan: "01"
subsystem: ui
tags: [react, heroui, tailwind, toast, cleanup]

requires:
  - phase: 03-monitoring-and-administration
    provides: all 12 views migrated to HeroUI v3; ui.tsx left with toast as its only consumer
provides:
  - ToastProvider/useToast with legacy parity in console-ui.tsx
  - legacy ui.tsx, legacy CSS, clsx and tailwind-merge removed
  - 04-01-PARITY.md (baseline diffs, toast decision, 13-row contract checklist)
affects: [04-02, 04-03]

actuals:
  tasks: 3
  commits: 1

tech-stack:
  added: []
  patterns:
    - "Template-string class composition with semantic HeroUI tokens (no cn/clsx/tailwind-merge)"

key-files:
  created:
    - .planning/phases/04-whole-console-verification-and-packaging/04-01-PARITY.md
  modified:
    - web/src/components/console-ui.tsx
    - web/src/main.tsx
    - web/src/App.tsx
    - web/src/index.css
    - web/package.json
    - web/package-lock.json
  deleted:
    - web/src/components/ui.tsx

key-decisions:
  - "D-02 fallback toast chosen over the native HeroUI toast. Native was rejected because its default is 4000ms, it pauses on hover, and its live-region semantics could not be confirmed as polite."
  - "useToast merged into the existing console-ui import in App.tsx; the App.tsx diff touches only the import line"

patterns-established:
  - "Shared console primitives live only in console-ui.tsx"

requirements-completed: [QA-04]

coverage:
  - id: D1
    description: "Toast moved into console-ui.tsx with legacy parity: 4200ms timer, 5 newest kept, one polite live region, dismiss button"
    requirement: QA-04
    verification:
      - kind: other
        ref: "npm --prefix web run typecheck && npm --prefix web run build"
        status: pass
  - id: D2
    description: "ui.tsx, legacy CSS, clsx and tailwind-merge removed; lockfile passes npm ci"
    requirement: QA-04
    verification:
      - kind: other
        ref: "grep for clsx|tailwind-merge|legacy-*|components/ui is empty; rm -rf node_modules && npm ci succeeds"
        status: pass
  - id: D3
    description: "Baseline parity: backend diff vs fb4d82b and lib/routes/pages diff vs 3500a55 are empty; 13-row checklist recorded"
    requirement: QA-04
    verification:
      - kind: other
        ref: "04-01-PARITY.md row-count check (13)"
        status: pass
---

# 04-01 Summary: Legacy UI Retirement and Parity Evidence

## Accomplishments
- The toast provider moved into `console-ui.tsx`. Its behaviour is unchanged, it now uses semantic tokens for colour, and the dismiss button has `type="button"`.
- `web/src/components/ui.tsx` is deleted, along with the legacy `.legacy-*` CSS and its palette. `.pb-safe`, the body and mono fonts and `#tester-heading` are kept.
- clsx and tailwind-merge are uninstalled. A clean `npm ci` from the updated lockfile succeeds.
- All baseline diffs are empty, and `package.json` changes only by the two removals. See `04-01-PARITY.md`.

## Deviations
- None in scope. The run degraded to sequential execution (`ISOLATION=none`) because HEAD differs from origin/HEAD.

## Notes for Later Plans
- `npm run build` deletes the tracked `web/dist/.gitkeep` because Vite empties `web/dist` before building. Restore the file before every commit.
- 04-03 must check visually: the toast colours (no dark red/green backgrounds now), and keyboard focus, which now relies only on HeroUI's focus styles because the legacy focus outline is gone.
