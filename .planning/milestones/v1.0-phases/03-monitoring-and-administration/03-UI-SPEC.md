---
phase: "3"
slug: monitoring-and-administration
status: approved
shadcn_initialized: false
preset: heroui-default
created: 2026-12-11
---

# Phase 3 — UI Design Contract

Migrate Overview, Analytics & Cost, Live Logs, Provider Health, Settings, and Backup & Restore to the HeroUI console for OPS-01 through OPS-08. Preserve the existing hash routes, typed admin API, auth and CSRF handling, and authenticated SSE feed. The roadmap, requirements, Phase 1 and 2 UI contracts, and current pages define the baseline. See [DESIGN.md](../../../../DESIGN.md), [Phase 3 roadmap](../../../ROADMAP.md#phase-3-monitoring-and-administration), [requirements](../../v1.0-REQUIREMENTS.md#monitoring-and-administration), and the [Phase 2 contract](../02-relay-configuration/02-UI-SPEC.md).

## Design System

| Property | Value |
|---|---|
| Tool | HeroUI v3 with Tailwind CSS v4 |
| Preset | Built-in HeroUI default light and dark themes |
| Component library | `@heroui/react` and `@heroui/styles` 3.2.9. Reuse shared console compositions for headers, feedback, forms, tables, and confirmation. |
| Charts | Existing Recharts. Use the same values to drive the figure and its HTML data table. |
| Icon library | Existing `lucide-react`. Hide decorative icons from assistive technology and give icon-only actions an accessible name and a focusable tooltip trigger. |
| Font | Existing Inter/system sans and JetBrains Mono/system mono stacks |

## Component Inventory

Enumerated by `node -p "Object.values(require('./web/node_modules/@heroui/react/package.json').exports).filter(entry => String(entry.import).startsWith('./dist/components/') && String(entry.import).endsWith('/index.js')).length"` — 87 components — `@heroui/react`@3.2.9 — 2026-12-11.

Cross-checked from the repository root with `find web/node_modules/@heroui/react/dist/components -mindepth 1 -maxdepth 1 -type d | wc -l`, which also returned 87. The table lists components relevant to these views.

| Component | Import path | Use |
|---|---|---|
| Button, Card, Surface | `@heroui/react` | Toolbars, flat metric groups, and working sections |
| Form, Label, Select, TextField, NumberField, FieldError | `@heroui/react` | Labeled filters and settings with linked units, instructions, and validation. Use a labeled native file input for restore selection. |
| Table, Disclosure, ScrollShadow | `@heroui/react` | Data tables, request details, and locally scrolling data |
| Alert, Chip, Skeleton, Spinner, EmptyState | `@heroui/react` | Visible load, error, and status feedback with text |
| AlertDialog, Tooltip | `@heroui/react` | Explicit restore confirmation and supplemental descriptions |

## Spacing Scale

| Token | Value | Usage |
|---|---|---|
| xs | 4px | Icon gaps and label-to-hint spacing |
| sm | 8px | Compact controls and row internals |
| md | 16px | Default gaps, panel padding on phones, and phone gutters |
| lg | 24px | Section spacing, larger panel padding, and tablet gutters |
| xl | 32px | Major groups and desktop gutters |
| 2xl | 48px | Subsection breaks |
| 3xl | 64px | Page-level breaks |

Preserve the 44px minimum touch target from earlier phases for reliable activation on phones. Apply safe-area padding through the shell.

## Typography

| Role | Size | Weight | Line height |
|---|---|---|---|
| Labels, dense data, chart axes and legends | 14px | 400, 600 for field and column labels | 1.5 |
| Body and input | 16px | 400 | 1.5 |
| Section headings and leading metrics | 20px | 600 | 1.2 |
| Page headings | 24px | 600 | 1.2 |

Use sentence case, tabular figures for metrics and table numbers, and monospace for IDs, model identifiers, and the maintenance report. Wrap full names and error details where the operator reads or copies them.

## Color

| Role | Value | Usage |
|---|---|---|
| Dominant (60%) | `background`, `foreground` | Console canvas and primary text |
| Secondary (30%) | `surface`, `surface-secondary`, `overlay`, and corresponding foreground tokens | Metric groups, tables, chart surfaces, and dialogs |
| Accent (up to 10%) | `accent`, focus token, contrast-checked primary button label | Selected navigation or range, visible focus, the primary action in each working section, and the leading requests or spend chart series |
| Semantic | `success`, `warning`, `danger` and accessible semantic variants | Healthy or completed, attention or stale, and failed or destructive states respectively. Use the danger button variant for restore confirmation. |

Use the default HeroUI radius and elevation. Derive flat SVG fills, strokes, axes, and overlays from the same active CSS tokens as the console. Use foreground for chart and table text that would lose contrast with muted tokens. Pair each line with a distinctive dash or marker and each adjacent category with a pattern, boundary, or direct label. Pair the same distinctions with named legends or labeled values. Chart series that represent distinct statuses may use semantic colors. Verify text at WCAG 2.1 AA contrast and essential chart marks at 3:1 against adjacent colors or an outline that delineates them in both themes.

## Shared Layout and Interaction

- Use one h1 and a wrapping action toolbar. Keep the shell's 1280px content maximum and 16px, 24px, and 32px gutters at phone, tablet, and desktop widths. At 320px and in short viewports, stack page sections, keep controls fully reachable, and limit horizontal overflow to named, keyboard-reachable tables or report regions. Keep rows and column headers associated when scrolling. Align desktop chart pairs only when their labels and values remain readable.
- Keep the heading and section geometry during initial load. Give each request region a named busy state and show empty copy after a successful empty response. On refresh failure retain the last successful data with a stale status and a scoped retry. Show independent successful sections during partial failure. Attribute values to their actual time range and prevent late responses from replacing newer range or filter results.
- Pair status color with visible text. Preserve the shell's route focus and expose focus on controls. Use polite live announcements for meaningful connection and operation transitions. Keep log rows and metrics out of live announcement regions. Respect reduced motion in spinners, transitions, and charts. Match copy and disabled state to the pending operation and block duplicate mutation submissions.

## Copywriting Contract

| Element | Copy |
|---|---|
| Overview controls and empty state | `Time range`, `Refresh overview`. `No traffic in this time range` with `Choose another range or send a request through the gateway.` Key pool uses `No providers configured` and links to `Providers`, or `No keys for this provider` and a link to `API Keys` when appropriate. |
| Analytics controls and empty state | `Analytics time range`, `Refresh analytics`, `View chart data`, `Hide chart data`. `No {metric} samples in this time range` with `Choose another range.` Use the affected metric name. For absent cost data with traffic, say `No cost data in this time range` and link to `Models & Pricing`. |
| Logs controls and connection | `Pause live logs`, `Resume live logs`, `Refresh logs`, `Apply filters`, `Clear filters`, `Load older logs`, `Show details for {request}`, `Hide details for {request}`. Status reads `Connecting to live updates…`, `Live`, `Reconnecting to live updates…`, or `Live rows paused`, with connection feedback still available while paused. |
| Logs empty and exhausted | `No request logs recorded` with `Send a request through the gateway, then refresh logs.` `No requests match these filters` with `Change or clear the filters.` When a populated collection has no cursor, show `End of request logs`. |
| Health controls and empty state | `Refresh health`, `Probe provider`, `Reset circuit`. Include provider context in accessible names. `No providers configured` with `Add a provider to monitor its health.` Show `Probing provider…` or `Resetting circuit…` with the affected row. |
| Settings controls and audit empty state | `Save settings` and `Saving settings…`. `Settings saved` and the returned or reloaded config version. `No audit entries yet` with `Security and admin actions will appear here when recorded.` |
| Backup and restore controls | `Download SQLite backup`, `Export encrypted JSON`, `Choose JSON bundle`. Show `No bundle selected` with `Choose an exported configuration JSON file to review its restore.` Show the selected filename before confirmation. |
| Restore confirmation | `Restore configuration?` Explain `Restoring this bundle replaces providers, upstream keys, routes, error rules, gateway keys, and model prices. Settings included in the bundle overwrite the current values.` Actions `Keep current configuration` and `Restore configuration`. While pending, show `Restoring configuration…`. On success show `Restored {providers} providers and {routes} routes.` |
| Maintenance | `Run maintenance`, `Running maintenance…`, `Maintenance completed`. Initial report area shows `Run maintenance to see a report.` |
| Load, pagination and retry errors | `Couldn't load {resource}. Check the gateway connection and retry.` If prior data remains, add `Showing the last loaded {resource}.` Use a named retry action for that resource. For cursor failure, keep rows and show `Couldn't load older logs. Try again.` |
| Mutation and download errors | `Couldn't save settings. Review the highlighted values or check the gateway response, then try again.` Use `Couldn't {probe the provider / reset the circuit / download the SQLite backup / export the configuration / run maintenance}. Check the gateway response and try again.` Display the gateway's safe detail next to the relevant action. |
| Restore errors | Unreadable or malformed file uses `Couldn't read this configuration JSON. Choose a valid exported bundle.` Gateway rejection uses `The gateway couldn't restore this bundle. Review the error and choose a compatible export or retry.` Show safe detail persistently. |

## View Contracts

### Overview (`#/overview`, OPS-01)

- Lead with request volume, success and error counts, failovers, latency and TTFB, gateway overhead, estimated USD spend, cache savings, and projected monthly cost. Keep gateway version, uptime, and requests since boot near the heading, with a distinct attention section for non-closed circuits and invalid or exhausted keys.
- Preserve the 1h, 24h, and 7d ranges and default to 24h. Use the current stats, health, and providers requests and `App.tsx` live tick from `request_log` and `key_status`. Background refresh keeps the selected range, keyboard focus, and open chart data. Preserve working sections if health or provider loading fails and use provider IDs as a readable fallback when names are unavailable.
- Keep traffic/failover/error and spend/savings time series, the model summary with request-count fallback when model costs are absent, and provider request share, spend, and TTFB. Show provider/key pool state with aliases or masked hints, text status and reason when present, and a readable no-keys state for configured providers with none.

### Analytics & Cost (`#/analytics`, OPS-02)

- Lead with spend, monthly 30-day projection, cost per 1,000 requests, cache savings, input/output tokens, and average TTFB with total latency. Preserve the 1h, 24h, 7d, and 30d ranges, default 24h, and manual refresh with the existing stats and providers queries. Label projections as estimates and use the selected range's actual duration.
- Keep spend/savings, latency/TTFB, token consumption including cache read, model and provider breakdowns, attempt outcomes, and key failure counts from `StatsDTO.actions` and `StatsDTO.key_failures`. Use provider key aliases or safe hints where available and numeric IDs as fallback. Label charts by displayed unit and make the request-count fallback explicit where cost is unavailable. Distinguish a missing sample from a measured zero.
- For both analytics and overview, give each chart a heading and labeled series, with a nearby keyboard-operable disclosure for a semantic data table. Use one row per time bucket or category, with full names, units, and the corresponding values, even if plotted axis labels are abbreviated. Tooltips supplement the table. Keep scale and units readable at phone width and place any overflow inside the named region. Compare both themes with a pointer-free pass, screen reader table navigation, and grayscale series identification.

### Live Logs (`#/logs`, OPS-03 and OPS-04)

- Lead with the request table, connection status, and pause/resume and refresh controls. Keep the authenticated `App.tsx` feed and buffer. Pause stops live rows from joining the view while leaving the shared connection and manual history controls available. Resume merges matching buffered rows. Display initial connection and reconnection distinctly from the paused list state.
- Keep `All statuses`, `2xx success`, `Errors`, and `Failovers only`, provider selection, and a labeled model filter with Enter and `Apply filters` support. Keep `status`, `provider_id`, and `model` query behavior and apply matching criteria to the merged view. Reset the history cursor on a fresh query. `Load older logs` uses the returned `next_before` to append within the same filter, retains rows on failure, and stops at the end. Keep focus stable during refresh, paging, and live updates.
- Merge by request ID, prefer the durable representation, and keep the same detail state and focus when it replaces a live row. Rows with absent request IDs use stable available row identity so distinct older records remain visible. The table shows time, status and SSE/failover indicators, requested model and path, provider, latency and TTFB, tokens and cost. Preserve filtered-empty, no-history, loading, and stale states.
- Provide a labeled disclosure button for each row. The details show request ID, requested and upstream model, provider and safe key hints, HTTP status and error, total latency, client-facing and upstream TTFB and gateway overhead, input/output/cache read/cache write tokens, estimated cost, and cache savings. Show priced model, pricing reason, match type, and tier threshold when the gateway supplies them. Display ordered attempts with provider, key hint, attempted model, classification, status, duration, and reason. Render missing fields as unavailable and make long errors readable without hover.

### Provider Health (`#/health`, OPS-05)

- Lead with the provider health collection under a compact gateway summary for uptime, requests since boot, SQLite size, and stored logs. Each provider shows its name and URL, enabled and health state, closed/open/half-open circuit state, EWMA TTFB, successes and failures, last probe and error, and total, active, rate-limited, exhausted, invalid, disabled, and in-flight key counts as supplied. Stack provider actions beneath their context when space is tight.
- Keep `Probe provider` and the existing non-closed circuit reset availability. Scope busy and result feedback to the provider. Show the probe result, duration and detail, and read back health after probe or reset. If the reset action disappears after a successful readback, return focus to that provider's heading or probe action. Reset affects runtime state and uses the existing immediate action. Keep any failed request and any failed follow-up health read distinct so the operator can retry the right action.

### Settings (`#/settings`, OPS-06)

- Lead with the runtime settings form and config version. Use one column on phones and up to three legible columns on desktops. Show units and ranges beside labeled fields. Hold typed edits during validation or failed saves, focus the first invalid field, and use the persisted values and config version after a successful save. When readback fails after a confirmed save, show a retry for readback and retain the last visible version as stale.
- Keep the security and admin audit history at the current 50-entry limit. Use a named table for timestamp, action, IP, summary, and status. Wrap long summaries and keep loading, empty, and retry feedback independent of the settings form. Refresh the audit after a successful write.

| Setting | Unit | Bounds and input step |
|---|---|---|
| Log retention | days | 1–365, step 1 |
| Maximum failover attempts | attempts | 1–40, step 1 |
| Retry budget | percent | 5–100, step 1 |
| Overall request deadline | ms | 5,000–600,000, step 1 |
| Default stream idle timeout | ms | 5,000–600,000, step 1 |
| Retry base backoff | ms | 20–5,000, step 1 |
| Balance refresh interval | hours | 0.5–168, step 0.5 |
| Model cache refresh interval | hours | 0.5–168, step 0.5 |
| Health probe interval | seconds | 30–86,400, step 1 |

Preserve previously persisted fractional hour values if the field was left untouched. Keep an empty edited field distinct from a numeric zero and prevent blank or invalid edits from silently coercing a value.

### Backup & Restore (`#/backup`, OPS-07 and OPS-08)

- Lead with two clearly labeled backup sections for the SQLite download and the encrypted configuration JSON export/restore. Keep separate downloadable formats and the gateway-provided SQLite attachment name. Present pending and error feedback by action and report completion when the gateway has returned the file or bundle.
- Make the JSON file picker reachable by Tab and operable with the keyboard. Read and parse the selected file locally and display its filename. Open a HeroUI AlertDialog for a parsed bundle. The dialog initially focuses the safe action, keeps title and actions visible if the body scrolls, and supports Escape before submission. Backdrop interaction leaves the confirmation open. Cancel clears the selection, restores focus, and sends no restore request. Confirmation alone sends the parsed bundle to the authenticated restore endpoint. Block duplicate submission, keep safe parse/server feedback visible, allow re-selection of the same file, and display the gateway's returned counts after success. Expose filenames and safe gateway details without showing bundle contents or secret material.
- Keep on-demand maintenance below the backup operations. Show indeterminate pending feedback until the gateway returns. Render the full returned report in a named, locally scrollable region with readable wrapping for long lines. Preserve the last report if a later run fails and label which run produced it. Give the new run's result or failure a persistent status.

## Acceptance Evidence

Use an isolated Rust gateway and database with real traffic and the existing authenticated admin APIs. Verify every route at representative phone, tablet, and desktop widths in light and dark modes. Use the chart data tables, range controls, live-log filters and details, health controls, settings form, file picker, restore confirmation, and report region with keyboard only. Verify request ID deduplication across live and durable rows, reconnect feedback, probe and reset readback, persisted settings and config version, both download formats, valid and invalid restore attempts, no restore request or config change after cancellation, and maintenance progress and report. Keep secrets out of evidence.

## UI Considerations

The confirmed criteria cover 98 state checks across 16 surfaces. Checks with shared acceptance criteria appear in the same row.

| Category | Elements | Status | Acceptance criterion |
|---|---|---|---|
| Empty | Overview charts and key pools, Analytics charts and breakdowns, Chart data tables, Log table, Request details, Provider health collection, Audit history | ✅ covered | After successful reads, show the relevant empty state from the copy contract. In a populated parent section, distinguish missing samples, no keys, absent attempt history, and zero values. Keep the controls for changing range or filters reachable. |
| Empty | Log filters and pagination, Runtime settings, Restore picker and dialog | ✅ covered | Blank filters keep the unfiltered query. An empty edited setting requires validation before save. With no bundle selected, only file selection is available for restore. |
| Loading | Overview metrics and range, Overview charts and key pools, Analytics metrics and range, Analytics charts and breakdowns, Chart data tables | ✅ covered | Keep headings and usable range controls visible. Label the busy section and retain the last successful result with its actual range until the selected range loads. |
| Loading | Log connection and pause, Log filters and pagination, Log table, Request details | ✅ covered | Identify initial SSE connection and reconnection in text. Show which table request is pending, preserve existing rows when paging, and keep details intact and usable while live rows reconcile with history. |
| Loading | Provider health collection, Provider health actions, Runtime settings, Audit history, Backup downloads, Restore picker and dialog, Maintenance action and report | ✅ covered | Label busy feedback for the affected section, provider, or action. Block duplicate submissions and keep independent sections available. |
| Error | Overview metrics and range, Overview charts and key pools, Analytics metrics and range, Analytics charts and breakdowns, Chart data tables, Log table, Request details, Provider health collection, Audit history | ✅ covered | Initial failure shows a scoped retry. Refresh failure keeps successful results and labels stale data. Missing optional request fields stay readable. |
| Error | Log connection and pause, Log filters and pagination, Provider health actions, Runtime settings, Backup downloads, Restore picker and dialog, Maintenance action and report | ✅ covered | Show reconnecting alongside history controls. Associate a fetch or mutation error with its action. Keep the cursor, edits, or last report available where applicable. Distinguish restore parse errors from server rejection and distinguish an action failure from a follow-up read failure. |
| Populated | Overview charts and key pools, Analytics charts and breakdowns, Chart data tables, Log table, Request details, Provider health collection, Audit history | ✅ covered | The selected range or filter matches the visible data. Every displayed chart value has a labeled table entry. Log rows have stable identities, attempts remain in order, and provider and audit statuses include text. |
| Partial | Overview charts and key pools, Analytics charts and breakdowns, Chart data tables, Log filters and pagination, Log table, Request details, Provider health collection, Audit history | ✅ covered | Keep successful data visible when an independent read fails. Use safe identifier fallbacks where names are missing, and distinguish absent samples, details, and audit fields from observed values. |
| Partial | Runtime settings, Restore picker and dialog | ✅ covered | Retain edited settings and show field-level errors beside invalid inputs. Show a parsed bundle filename before confirmation and surface any server rejection without exposing the bundle contents. |
| Overflow | Overview metrics and range, Overview charts and key pools, Analytics metrics and range, Analytics charts and breakdowns, Chart data tables, Log connection and pause, Log filters and pagination, Log table, Request details, Provider health collection, Provider health actions, Runtime settings, Audit history, Backup downloads, Restore picker and dialog, Maintenance action and report | ✅ covered | At 320px, section controls wrap or stack. Wide tables and reports scroll in named keyboard-reachable regions. At short viewport heights, the restore dialog keeps the title and actions reachable while its body scrolls. |
| Zero, one, or many | Overview charts and key pools, Analytics charts and breakdowns, Chart data tables, Log table, Request details, Provider health collection, Audit history | ✅ covered | A single chart sample, log row, attempt, provider, key, or audit entry remains readable with its labels. Multiple items preserve order and headings. Log pagination ends when the cursor is absent. Empty collections show the corresponding empty copy or an unavailable indicator. |
| Long text | Overview metrics and range, Overview charts and key pools, Analytics metrics and range, Analytics charts and breakdowns, Chart data tables, Log connection and pause, Log filters and pagination, Log table, Request details, Provider health collection, Provider health actions, Runtime settings, Audit history, Backup downloads, Restore picker and dialog, Maintenance action and report | ✅ covered | Long model names, IDs, URLs, metrics, errors, audit summaries, and filenames wrap or stay accessible in their named detail region. Technically formatted report lines remain readable by keyboard, and long values leave adjacent actions reachable. |

## Registry Safety

| Registry | Blocks used | Safety gate |
|---|---|---|
| None | None | Uses installed HeroUI and existing console components |

## Checker Sign-Off

- [x] Dimension 1 Copywriting passed
- [x] Dimension 2 Visuals passed
- [x] Dimension 3 Color passed
- [x] Dimension 4 Typography passed
- [x] Dimension 5 Spacing passed
- [x] Dimension 6 Registry Safety passed
- [x] Dimension 7 Inventory Provenance passed

Approved on 2026-12-11 after UI state coverage confirmation.
