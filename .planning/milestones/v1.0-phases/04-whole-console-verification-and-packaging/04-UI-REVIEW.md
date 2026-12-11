# Phase 04 — UI Review

**Audited:** 2026-12-11
**Baseline:** Phase 04 UI-SPEC.md, inherited Phase 1–3 contracts, and DESIGN.md
**Screenshots:** Captured 3/3 (desktop 1440×900, tablet 768×1024, mobile 375×812) from the local server. These show the signed-out first paint only.
**Interaction captures:** off (workflow.ui_interaction_capture is false)

---

## Pillar Scores

| Pillar | Score | Key Finding |
|--------|-------|-------------|
| 1. Copywriting | 3/4 | Most task copy is specific, but API Keys uses an unlabeled “Refresh” action and two dashboard errors diverge from the approved wording. |
| 2. Visuals | 3/4 | The captured sign-in surface is calm and centered, while its title is visually subordinate to the inherited 24px heading contract. |
| 3. Color | 3/4 | Semantic surfaces and status colors dominate. Primary foreground overrides repeat a raw `--eclipse` value instead of a named semantic foreground token. |
| 4. Typography | 2/4 | Sign-in heading is 16px and mobile navigation labels are 11px, below the 24px heading and 14px navigation contracts. |
| 5. Spacing | 3/4 | The 4px spacing grid is broadly followed, with small authored exceptions such as 2px mobile-nav gaps and 11px bottom-nav labels. |
| 6. Experience Design | 3/4 | Loading, stale, error, empty, and destructive-confirmation patterns are well represented. Some error and prerequisite copy remains inconsistent with the contract. |

**Overall: 17/24**

---

## Top 3 Priority Fixes

1. **Restore contracted typography hierarchy** — The sign-in title does not read as a 24px page heading, and 11px mobile navigation is difficult to scan — use the 24px/600 heading size and at least the contracted 14px navigation size, then let labels wrap or adjust the bar layout.
2. **Use task-specific action and error copy consistently** — “Refresh” does not identify the API Keys resource, while overview/analytics failures use “Could not” instead of the approved “Couldn't load {resource}…” — name the refreshed list and align error messages with the copy contract.
3. **Replace repeated raw foreground overrides with a named semantic token** — Several primary actions set `--button-fg: var(--eclipse)` directly — centralize the approved contrast-checked foreground in a semantic utility/token to keep light/dark behavior auditable.

---

## Detailed Findings

### Pillar 1: Copywriting (3/4)

- **WARNING:** API Keys exposes a generic `Refresh` button at `web/src/pages/ApiKeysPage.tsx:494-496`. The inherited action contract names resource refreshes, such as “Refresh logs”; use “Refresh API keys” or “Refresh keys” so the action is self-describing.
- **WARNING:** Overview and Analytics load failures say “Could not load …” at `web/src/pages/OverviewPage.tsx:152` and `web/src/pages/AnalyticsPage.tsx:79`, while the Phase 4 copy contract specifies “Couldn't load {resource}. Check the gateway connection and retry.” Keep an actionable retry and align the title/description with that contract.
- Most configuration actions, empty-state copy, restore warnings, and mutation errors are specific and user-oriented. The copy scan found no “Click Here” or bare “Submit” labels.

### Pillar 2: Visuals (3/4)

- **WARNING:** Captured desktop, tablet, and mobile first-paint screenshots show a clear, centered sign-in card with an obvious full-width primary action and a restrained canvas. At all three captured widths, however, the title is much smaller than the form action and is not the strongest heading in the card. This is corroborated by `web/src/App.tsx:430`, where the title uses `text-base`.
- **WARNING:** The sign-in card’s brand mark and product name are distinct, and the theme control is named and tooltip-backed through `ThemeCommand` in `web/src/components/console-ui.tsx:31-47`. The audit screenshots cover only the signed-out first paint, so they do not establish visual parity for authenticated views.
- Phase evidence reports that the 12 view matrix was captured in both themes and all three target widths. That evidence is favorable, though the screenshot sample in this audit did not inspect those route states directly.

### Pillar 3: Color (3/4)

- Semantic background, surface, border, muted text, accent, and status utilities are used across the shell and shared UI. No hardcoded hex or RGB colors were found in application TSX/CSS.
- **WARNING:** Primary foreground styling is repeated as `[--button-fg:var(--eclipse)]` in multiple page components, including `web/src/pages/ProvidersPage.tsx:588`, `web/src/pages/SettingsPage.tsx:244`, and `web/src/components/console-ui.tsx:437`. The contrast choice may be intentional, but the raw neutral override is not self-documenting as a semantic role and is harder to audit consistently against the default theme.
- The visible sign-in capture uses a bright blue primary action against a pale neutral canvas and white surface. The primary action is the sole prominent accent in the captured composition. Authenticated data views were not visually sampled here.

### Pillar 4: Typography (2/4)

- **WARNING:** The sign-in title is `text-base font-semibold` (16px), while the UI contract calls for a 24px/600 sign-in heading. See `web/src/App.tsx:430`. The page heading shared component correctly uses `text-2xl/[1.2]` in `web/src/components/console-ui.tsx:63`.
- **WARNING:** Mobile quick-navigation labels use `text-[11px]` at `web/src/App.tsx:573,578`. Phase 1’s inherited contract explicitly says not to reduce type to squeeze labels and calls for 14px navigation text. The captured 375px view is legible at a glance, but the size is below the contracted dense-data/navigation role.
- The app uses the specified Inter/system sans and JetBrains Mono/system mono stacks. Tabular figures are present for operational values. Authored text includes 12px, 14px, 16px, 20px, 24px, and the 11px navigation exception, so the size range is broader than the four declared roles.

### Pillar 5: Spacing (3/4)

- Most spacing uses the declared 4px grid, including 8px gaps, 16px phone gutters, 24px surface padding, and 32px desktop shell gutters.
- **WARNING:** The mobile quick-navigation row uses `gap-0.5` and `px-0.5` (2px) at `web/src/App.tsx:568,573,578`, outside the authored scale. The 11px text is the larger readability issue, but these small spacing exceptions also make the bottom bar denser than the contract.
- Toast placement, 8px stack gap, 16px desktop edge offsets, and 80px mobile bottom clearance match the specified parity behavior in `web/src/components/console-ui.tsx:649`.

### Pillar 6: Experience Design (3/4)

- **WARNING:** API Keys disables “Add Keys” when no provider exists, then displays “Add a provider before adding API keys.” at `web/src/pages/ApiKeysPage.tsx:497-499`. The disabled prerequisite is explained, but the action has no direct route to satisfy that prerequisite. Consider making the guidance actionable with a Providers link or a clear next-step action.
- Shared data regions expose loading status, skeleton geometry, retryable first-load errors, stale data, and scoped refresh feedback in `web/src/components/console-ui.tsx:73-267`. Empty-state content is passed per view.
- Destructive actions use explicit confirmation and pending-state protection in `web/src/components/console-ui.tsx:490-562`. The Phase 4 browser evidence records cancellation, zero writes, and confirmed operation checks.
- The sign-in capture shows a visible focus ring on the password input. The automated and manual evidence records wider keyboard and accessibility coverage. This audit’s interaction capture was off, so no interaction states beyond the static screenshots are claimed.

---

## Files Audited

- `web/src/App.tsx`
- `web/src/components/console-ui.tsx`
- `web/src/components/console-chart.tsx`
- `web/src/index.css`
- `web/src/pages/ApiKeysPage.tsx`
- `web/src/pages/AnalyticsPage.tsx`
- `web/src/pages/OverviewPage.tsx`
- `web/src/pages/ProvidersPage.tsx`
- `web/src/pages/SettingsPage.tsx`
- `DESIGN.md`
- `.planning/phases/04-whole-console-verification-and-packaging/04-UI-SPEC.md`
- `.planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md`
- `.planning/phases/02-relay-configuration/02-UI-SPEC.md`
- `.planning/phases/03-monitoring-and-administration/03-UI-SPEC.md`
