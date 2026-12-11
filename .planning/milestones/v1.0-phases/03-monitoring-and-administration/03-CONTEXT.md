# Phase 3: Monitoring and Administration - Context

**Gathered:** 2026-12-11
**Status:** Ready for planning

<domain>
## Phase Boundary

Migrate Overview, Analytics & Cost, Live Logs, Provider Health, Settings, and Backup & Restore to the existing HeroUI v3 console. Preserve the current gateway features, API and event contracts, routes, and operator workflows. Requirements OPS-01 through OPS-08, the Phase 3 UI contract, and the roadmap define the boundary.

</domain>

<decisions>
## Implementation Decisions

### Provider charts

- **D-01:** Display the Analytics & Cost provider breakdown as ranked horizontal bars, consistent with Overview's existing provider request bars.
- **D-02:** Rank all providers by spend when cost data is available, falling back to request share when cost data is unavailable. Show the value and percentage of the relevant total beside every bar, and include every provider in the accessible chart data table.
- **D-03:** Sort equal values by provider name and then provider ID for a stable order.

### Request details

- **D-04:** Show ordered attempts first in expanded Live Logs details so operators can trace failures and failovers.
- **D-05:** Keep multiple request details open at the same time. Present attempts as a numbered list, wrapping full model names and reasons within each attempt.
- **D-06:** After the attempts, group remaining request fields under labeled Timing, Usage, and Pricing headings.

### Provider health

- **D-07:** Keep circuit state beside the provider name. Place key availability beside its counts on wide screens and stack the regions on phones.
- **D-08:** Lead the key count sequence with active keys, followed by rate-limited, exhausted, invalid, and disabled counts. Preserve total and all status counts required by the UI contract.
- **D-09:** Keep Probe provider as the primary action and Reset circuit as a secondary action when the circuit is non-closed.

### Runtime settings

- **D-10:** Group settings under labeled sections. Use Retries for maximum attempts, retry budget, and base backoff; Timeouts for request deadline and stream idle timeout; Background intervals for balance, model, and health refresh intervals; and Logs and retention for log retention.
- **D-11:** Use a responsive grid within each section, stacking fields on phones and using up to three legible columns on desktop as specified by the UI contract.
- **D-12:** Keep one Save settings action for changes across all sections.

### the agent's Discretion

No decisions were delegated. Use the approved Phase 3 UI contract for details not revisited in this discussion.

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Scope and product constraints
- `.planning/ROADMAP.md` — Phase 3 goal, views, dependencies, requirements, and success criteria.
- `.planning/REQUIREMENTS.md` — OPS-01 through OPS-08 and release acceptance requirements.
- `.planning/PROJECT.md` — Product boundary, HeroUI v3 constraints, compatibility expectations, and delivery quality.
- `AGENTS.md` — Repository architecture and engineering rules.

### Console design
- `DESIGN.md` — HeroUI default light and dark theme design guidance.
- `.planning/phases/01-design-foundation-sign-in-and-navigation/01-UI-SPEC.md` — Shared shell, design tokens, and console interaction contract.
- `.planning/phases/02-relay-configuration/02-UI-SPEC.md` — Existing HeroUI console patterns and page behavior.
- `.planning/phases/03-monitoring-and-administration/03-UI-SPEC.md` — Approved specification for all six Phase 3 views, including copy, state, responsive, accessibility, and browser acceptance requirements.
- `.planning/phases/02-relay-configuration/02-CONTEXT.md` — Settled Phase 2 phone table behavior and reusable console composition.

### Codebase patterns
- `.planning/codebase/ARCHITECTURE.md` — SPA, API, event feed, and gateway integration.
- `.planning/codebase/CONVENTIONS.md` — Frontend structure and implementation conventions.
- `.planning/codebase/STACK.md` — Installed frontend framework and chart library versions.

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- `web/src/components/console-ui.tsx` provides the Phase 1 HeroUI console compositions for data regions, forms, feedback, tables, and confirmation dialogs.
- `web/src/lib/api.ts` provides the typed admin DTOs and same-origin client with session, CSRF, and HTTP error handling. `web/src/lib/format.ts` provides common number, currency, and duration formatting.
- `web/src/pages/OverviewPage.tsx` already displays provider request share with horizontal bars. `web/src/pages/AnalyticsPage.tsx` has the provider cost breakdown and uses Recharts.
- `web/src/pages/LogsPage.tsx` already supports multiple expanded request rows and renders attempt history. `web/src/pages/HealthPage.tsx` already has provider-scoped probe and circuit reset actions.
- `web/src/App.tsx` owns authenticated routing, live EventSource events, and request log/key status refresh signals.

### Established Patterns
- Pages own their data queries, form state, and mutations while calling the shared typed API client.
- Use installed HeroUI v3 components and semantic theme tokens. Keep Recharts for charts and preserve the existing DTO, SSE, API, and hash route behavior.
- Phase 2 established accessible, locally scrollable table regions for wide phone content. The Phase 3 contract additionally requires nearby semantic chart tables and readable full details.

### Integration Points
- Migrate the existing six page entry points: `web/src/pages/OverviewPage.tsx`, `AnalyticsPage.tsx`, `LogsPage.tsx`, `HealthPage.tsx`, `SettingsPage.tsx`, and `BackupPage.tsx`.
- `web/src/App.tsx` and `web/src/routes.tsx` provide shell navigation and existing hash-route integration.
- Use the existing typed endpoints and `App.tsx` event stream. This phase does not change Rust backend behavior, the database, or the admin API.

</code_context>

<specifics>
## Specific Ideas

- Show all providers in ranked order with their value and percentage. A tie uses provider name and provider ID.
- Keep each expanded request's attempt trail first and let operators compare multiple expanded requests.
- The user supplied a HeroUI Pro archive at `/home/ubuntu/.t3/userdata/attachments/32d1306f-7cb3-4208-b785-dffa62ca754d-3443ea11-df70-4ff8-afbf-3e585356f2e5-rar.rar` as an optional reference. Its chart examples use Recharts and an older HeroUI provider setup. The installed HeroUI v3 and the approved Phase 3 UI contract define implementation compatibility.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>

---

*Phase: 03-Monitoring and Administration*
*Context gathered: 2026-12-11*
