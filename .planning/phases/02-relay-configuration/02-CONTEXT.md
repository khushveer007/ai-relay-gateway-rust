# Phase 2 — Relay Configuration Context

- **Gathered** 2026-12-10
- **Status** Ready for planning

<domain>

## Phase Boundary

Migrate Providers, API Keys, Routes, Gateway Keys, Models & Pricing, and Error Rules to the existing HeroUI v3 console foundation. The roadmap, CONF-01 through CONF-08, and approved Phase 2 UI contract define the workflows, payload semantics, and gateway acceptance checks.

</domain>

<decisions>

## Implementation Decisions

### Mobile data collections

- **D-01:** Keep wide tables as semantic tables on phones. Give each table a named, keyboard-reachable horizontal scroll region and let the entire table scroll together, including the identifying column. Retain the flat section layout for Routes and its keyboard-operable failover chain.
- **D-02:** Put secondary actions in an accessible **More** menu on phones where a row has multiple actions. Give the trigger a row-specific accessible name. Keep a commonly used action directly visible where it helps the workflow. Destructive actions use the approved confirmation dialog.
- **D-03:** Show a short **Scroll table horizontally** hint when the table overflows. Keep the hint by the scroll region so operators can find it on devices that hide scrollbars.

### API key diagnostics

- **D-04:** Show the latest Test, Check balance, or Recheck result in the affected key's Details cell. Label the operation and keep its pending state, returned details, or request error readable there. Track the result by key ID so a list refresh preserves its association. Use the key alias or hint when identifying the row to the operator.

### Models and Pricing

- **D-05:** Use local HeroUI tabs with keyboard navigation for the existing Models and Pricing views. Keep Models as the initial selection and keep the existing page hash.

### Agent discretion

The operator chose horizontal scrolling and delegated the remaining presentation decisions. The planner can choose the direct row action for each table, the overflow detection approach, and how diagnostic state is represented in the page.

</decisions>

<canonical_refs>

## Canonical References

Read these before planning or implementing Phase 2.

- `.planning/ROADMAP.md` defines the Phase 2 scope, success criteria, and view pairs.
- `.planning/REQUIREMENTS.md` defines CONF-01 through CONF-08 and the verification requirements.
- `.planning/PROJECT.md` records product scope, compatibility constraints, and the design system.
- `AGENTS.md` describes the repository's engineering and verification rules.
- `DESIGN.md` defines the HeroUI default theme guidance.
- `.planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md` defines the shared shell and per-view handoff checklist.
- `.planning/phases/02-relay-configuration/02-UI-SPEC.md` is the approved contract for the six views, including copy, form semantics, responsive states, and browser acceptance.

</canonical_refs>

<code_context>

## Existing Code Insights

### Reusable Assets

- `web/src/components/console-ui.tsx` supplies `ConsoleDataRegion` for accessible table regions and load states, `ConsoleActionsMenu` for HeroUI row actions, and shared form, feedback, and dialog compositions.
- `web/src/pages/ApiKeysPage.tsx` has distinct handlers for test, balance check, and recheck. They use the existing DTO IDs and refresh the key list after gateway responses. These handlers currently surface results through toasts.
- `web/src/pages/ModelsPricingPage.tsx` owns the Models and Pricing selection locally and starts on Models.

### Established Patterns

- Configuration pages own their queries, form values, and mutation handlers. `web/src/lib/api.ts` supplies typed DTOs, the same-origin admin client, session-aware error handling, and mutation CSRF handling.
- The shared table composition already provides a labeled and focusable scroll region. The approved Phase 2 UI contract adds per-view constraints on readable long values, pending feedback, and retained data after refresh failures.

### Integration Points

- `web/src/App.tsx` and `web/src/routes.tsx` connect the signed-in shell to the existing hash routes.
- The six migration entry points are `web/src/pages/ProvidersPage.tsx`, `web/src/pages/ApiKeysPage.tsx`, `web/src/pages/RoutesPage.tsx`, `web/src/pages/GatewayKeysPage.tsx`, `web/src/pages/ModelsPricingPage.tsx`, and `web/src/pages/ErrorRulesPage.tsx`.

</code_context>

<specifics>

## Specific Ideas

Verify the scroll region with keyboard and touch at the contract's 320px width. Check that the final action column remains reachable and that a key's diagnostic result stays associated with its row after gateway readback.

</specifics>

<deferred>

## Deferred Ideas

None.

</deferred>
