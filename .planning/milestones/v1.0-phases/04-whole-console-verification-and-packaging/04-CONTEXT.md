# Phase 4: Whole-Console Verification and Packaging - Context

**Gathered:** 2026-12-11
**Status:** Ready for planning

<domain>
## Phase Boundary

Retire the remaining legacy frontend UI, styles, and dependencies, then verify the entire redesigned console on the embedded Rust gateway: responsive layouts (QA-01), accessibility (QA-02), real-backend workflows (QA-03), source cleanliness and baseline parity (QA-04), and frontend/Rust/Docker packaging (QA-05). No new capabilities, backend changes, or CI features beyond what is listed here.

</domain>

<decisions>
## Implementation Decisions

### Toast migration and legacy removal
- **D-01:** Replace the legacy `ToastProvider`/`useToast` (the only remaining `web/src/components/ui.tsx` consumers, in `web/src/main.tsx` and `web/src/App.tsx`) with HeroUI v3's native toast. Preserve current placement, auto-dismiss timing, and polite screen-reader announcement of status.
- **D-02:** Fallback only if HeroUI 3.2.9 toast cannot match the current announcement/timing behavior: move a minimal (~40-line) provider into `web/src/components/console-ui.tsx`. Planner must verify the HeroUI toast API before choosing.
- **D-03:** Delete `web/src/components/ui.tsx` entirely once toasts move. Repoint any `cn` usage to the console-ui equivalent or inline it.
- **D-04:** Remove `clsx` and `tailwind-merge` from `web/package.json` (only `ui.tsx` uses them) and regenerate the lockfile. Remove the `.legacy-view` / `.legacy-notifications` rules from `web/src/index.css`. Keep `.pb-safe` only if a consumer still references it. — **Reversibility:** reversible — dependencies can be re-added and the file restored from git.

### Browser and accessibility tooling
- **D-05:** Commit one repeatable browser check: Playwright and `@axe-core/playwright` as `web/` devDependencies, with a single spec that signs in and visits sign-in plus all 12 hash routes, in both themes, at three widths, running axe on each view.
- **D-06:** Do not add the browser suite to CI in this phase (it would require gateway seeding and credentials in CI, which is a new capability). Run it locally against an isolated gateway and database.
- **D-07:** Record manual keyboard and screen-reader checks as written evidence alongside the automated results.

### Docker and packaging
- **D-08:** Build and smoke-test the native amd64 runtime image locally once Docker daemon access is fixed (the user's account is added to the `docker` group, or commands run with sudo). The smoke test confirms the embedded SPA, assets, same-origin admin API, and SSE are served by the gateway process alone.
- **D-09:** Cover arm64 through the existing `.github/workflows/release.yml` matrix rather than adding a CI buildx job. A local QEMU buildx arm64 build is optional and only needed if arm64 proof is required before release.
- **D-10:** Never publish binaries or images from local builds (AGENTS.md rule 10).

### Evidence matrix
- **D-11:** Widths: 320px (contract minimum), 768px, 1440px.
- **D-12:** Screen reader: Orca on the local Linux host.
- **D-13:** Screenshots: one per view × theme × width (sign-in + 12 views, about 78 images), with secrets redacted. Interaction and workflow checks go in a written results table, not screenshots.
- **D-14:** After fixes, rerun only the checks the fix affects.

### Claude's Discretion
The user accepted the recommendations as proposed. The spec file layout, script names, and evidence document structure are up to the planner.

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Requirements and scope
- `.planning/REQUIREMENTS.md` — QA-01..QA-05 acceptance text
- `.planning/ROADMAP.md` §Phase 4 — success criteria and plans 04-01..04-03
- `.planning/PROJECT.md` — constraints (visual system, compatibility, deployment, quality)
- `AGENTS.md` — engineering rules (rule 7 build order, rule 10 release via GitHub Actions) and verification commands
- `DESIGN.md` — HeroUI v3 default-theme guidance

### UI contracts to check against delivered views
- `.planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md`
- `.planning/phases/02-relay-configuration/02-UI-SPEC.md`
- `.planning/phases/03-monitoring-and-administration/03-UI-SPEC.md`
- `.planning/phases/02-relay-configuration/02-CONTEXT.md` — mobile table, More menu, scroll hint decisions
- `.planning/phases/03-monitoring-and-administration/03-CONTEXT.md` — charts, request details, health, settings decisions

### Prior evidence patterns
- `.planning/phases/0{1,2,3}-*/*-BROWSER-EVIDENCE.md` — prior ad-hoc Playwright/axe evidence format

### Packaging
- `src/static_assets.rs`, `Dockerfile`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`
- `.planning/codebase/TESTING.md` — existing test gates and the dashboard smoke assertion

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- `web/src/components/console-ui.tsx`: shared HeroUI compositions; the destination for any fallback toast and `cn`.
- `tests/integration.rs` dashboard smoke assertion: already checks `/` returns the SPA with asset references.

### Established Patterns
- Legacy CSS is scoped under `:where(.legacy-view, .legacy-notifications)` in `web/src/index.css` (74 lines).
- `web/src/components/ui.tsx` (306 lines) exports cn, ToastProvider, useToast, Card, Button, Badge, StatusBadge, Input, Textarea, Select, Field, Modal, CopyButton, PageHeader. Only the toast exports are still imported.
- No frontend test runner exists yet. Gates are `tsc --noEmit` and `vite build`.

### Integration Points
- `web/src/main.tsx` (ToastProvider) and `web/src/App.tsx` (useToast).
- The Dockerfile web-builder stage runs `npm ci || npm install` followed by typecheck and build, so the lockfile must stay consistent after the dependency removal.
- CI has no Docker job. The release workflow builds the x86_64/AArch64 binaries.

</code_context>

<specifics>
## Specific Ideas

- Docker daemon access is currently denied in the working session (`/var/run/docker.sock` permission). This must be resolved before D-08.

</specifics>

<deferred>
## Deferred Ideas

- Run the Playwright/axe browser suite in CI with a seeded gateway (future phase/milestone).
- Dedicated CI buildx multi-arch Docker job.

</deferred>

---

*Phase: 04-whole-console-verification-and-packaging*
*Context gathered: 2026-12-11*
