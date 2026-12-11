---
phase: "2"
slug: "relay-configuration"
status: approved
reviewed_at: "2026-12-10"
shadcn_initialized: false
preset: none
created: "2026-12-10"
---

# Phase 2 — UI Design Contract

**Scope:** Migrate Providers, API Keys, Routes, Gateway Keys, Models & Pricing, and Error Rules to the approved HeroUI v3 console foundation. Preserve their existing typed API, payload semantics, route hashes, auth and CSRF flow, shared theme, and all capabilities required by CONF-01 through CONF-08. Do not add product workflows or change server behavior. Sources are the Phase 1 approved UI contract, DESIGN.md, AGENTS.md, REQUIREMENTS.md, and the six existing page implementations.

## Design System

| Property | Value |
|----------|-------|
| Tool | HeroUI v3 with native React components and Tailwind CSS v4. The shadcn initialization gate remains inapplicable because the approved project design system is HeroUI and no `components.json` exists. |
| Preset | HeroUI built-in default light and dark themes, no custom preset or palette. |
| Component library | `@heroui/react` and `@heroui/styles`, installed at 3.2.9. Use the phase 1 `console-ui.tsx` compositions and extend them for shared page behavior. |
| Icon library | Existing `lucide-react`. Decorative icons are hidden from assistive technology. Give icon-only actions a stable accessible name and a tooltip on hover and keyboard focus. |
| Font | Existing Inter/system sans and JetBrains Mono/system mono fallback. Do not add a font download. |

## Component Inventory

Enumerated by `node -p "Object.keys(require('@heroui/react/package.json').exports || {}).length"` — 90 components — `@heroui/react`@3.2.9 — 2026-12-10.

Mismatch: package export map reported 90, filesystem has 87 component directories under `node_modules/@heroui/react/dist/components`.

Filesystem cross-check command: `find node_modules/@heroui/react/dist/components -mindepth 1 -maxdepth 1 -type d | wc -l`. The package export count includes more entries than component directories. This inventory is non-exhaustive and is not an allowlist.

| Component | Import path | Notes |
|-----------|-------------|-------|
| Button, ButtonGroup | `@heroui/react` | One primary action per form or view context; semantic secondary, tertiary, outline, ghost, and danger variants. |
| Surface, Card | `@heroui/react` | Flat, named working sections. Avoid a card around every table or nested card decoration. |
| Form, TextField, Input, Textarea, Label, FieldError, Select, NumberField, Checkbox, Switch, Disclosure | `@heroui/react` | Visible linked labels and validation. Preserve native empty values, nullable values, defaults, units and bounds. Use Disclosure for provider advanced options. |
| Table, ScrollShadow | `@heroui/react` | Semantic row and column headers; put wide data in a bounded, keyboard-reachable horizontal scroll region. |
| Modal, AlertDialog, Dialog, Toast, Alert | `@heroui/react` | Modal for forms and details; AlertDialog for irreversible deletion/revocation. Persistent feedback stays inline. Toast acknowledges an operation without replacing a result. |
| Chip, Badge, Spinner, Skeleton, EmptyState | `@heroui/react` | Pair status colors with text. Label loading states and distinguish true empty results from filtered results. |
| Tooltip, Dropdown, Popover, Separator | `@heroui/react` | Tooltips supplement accessible names. Dropdown is for row actions, never page navigation. |

## Shared Page and Interaction Contract

- Keep the Phase 1 shell, `#/providers`, `#/keys`, `#/routes`, `#/gateway-keys`, `#/models`, and `#/rules` links, active-route behavior, theme handling, and focus transfer. Each view has one visible h1, a short description when it explains domain behavior, and a wrapping toolbar with one primary action.
- Preserve the Phase 1 1280px max content width, desktop 32px gutters, tablet 24px gutters, phone 16px gutters, and `min-width: 0` content column. Forms and forms in overlays use one column on phones and at most 2–3 columns when each field remains legible. Toolbars wrap; never squeeze or hide actions.
- Use HeroUI semantic tokens in both themes. The 60/30/10 hierarchy is relative emphasis: 60% background/canvas and working area, 30% surface/sidebar and neutral sections, at most 10% accent. Keep accent for the view's single primary action, selected route or tab, and visible focus. Use success, warning, and danger only for semantic statuses or destructive actions. Never use color alone to communicate status.
- Preserve the 4px spacing rhythm: 4px icon and label gaps, 8px compact control gaps, 16px field and phone spacing, 24px section spacing, 32px desktop gutter and major groups, 48px subsection breaks, and 64px page-level breaks. Use 44px minimum touch targets on touch layouts.
- Authored body and input text is 16px/400/1.5, labels and dense data 14px/400/1.5 (600 for field labels), section headings 20px/600/1.2, and page headings 24px/600/1.2. Use tabular figures for counters, limits and prices, and monospace for keys, patterns, headers, IDs and code.
- Keep names and ordinary prose wrapping. Long technical values wrap where legible; otherwise show a keyboard accessible detail or copy action. Tables scroll within a named region, with their headers and row actions identifiable. Don't introduce page-level horizontal clipping.
- Use native links for navigation and buttons for actions. Every interactive element has a visible focus state, a stable accessible name and disabled explanation when the reason is not obvious. Dialogs contain focus, dismiss with Escape when safe, return focus to the opener, and keep primary and cancel actions reachable while their body scrolls. Respect reduced motion.
- Initial loads retain the page title and table/section geometry and show a labeled busy state. Render empty state only after a successful empty response. Distinguish no records from no filter matches. Refresh failure retains the last successful data with inline stale status and a scoped retry; first-load failure shows a retryable inline error. Keep good sections visible after partial failure. Pending mutations block duplicate submissions and conflicting actions, announce one result, retain non-secret edits on failure, and focus the first invalid field. Never render or log stored upstream secrets.

## Spacing Scale

| Token | Value | Usage |
|-------|-------|-------|
| xs | 4px | Icon gaps, label-to-hint spacing |
| sm | 8px | Field internals, compact action gaps |
| md | 16px | Default form gaps, phone gutters |
| lg | 24px | Section spacing, tablet gutters |
| xl | 32px | Major groups, desktop gutters |
| 2xl | 48px | Subsection breaks |
| 3xl | 64px | Page-level spacing |

Exceptions: 44px minimum touch targets on touch layouts, on the same 4px grid. Safe-area insets add only the required device clearance.

## Typography

| Role | Size | Weight | Line Height |
|------|------|--------|-------------|
| Body and input | 16px | 400 | 1.5 |
| Label and dense data | 14px | 400; 600 for field labels | 1.5 |
| Section heading | 20px | 600 | 1.2 |
| Page heading | 24px | 600 | 1.2 |

Use sentence case, normal letter spacing, tabular figures for quantities and prices, and the existing mono family for technical values. Preserve native component typography where it supplies equivalent hierarchy.

## Color

| Role | Value | Usage |
|------|-------|-------|
| Dominant (60%) | HeroUI `background` / `foreground` | Canvas and primary content. |
| Secondary (30%) | HeroUI `surface`, `surface-secondary`, `overlay` and their foreground tokens | Sections, fields, dialogs, menus and secondary working areas. |
| Accent (10%) | HeroUI `accent` / `accent-foreground`, derived focus | One primary action per context, selected model view, and visible keyboard focus. Keep actual use restrained. |
| Destructive | HeroUI `danger` / `danger-foreground` | Confirmed delete and revoke actions and real error states only. |

Accent reserved for: primary view/form action, selected model/pricing view, and keyboard focus. Use success for completed/healthy/enabled, warning for rate limited, partial, stale or ambiguous, and danger for failed, invalid, disabled only when semantically represented as an error, or destructive confirmation. Pair each status color with text. Retain HeroUI default radius and elevation; add no gradients, blur, custom shadow, or color-mode-specific component values.

## Copywriting Contract

| Element | Copy |
|---------|------|
| Primary CTA — Providers | `Add Provider`; empty-state action `Add First Provider`. |
| Primary CTA — API Keys | `Add Keys`; submit `Encrypt & Add Keys`. |
| Primary CTA — Routes | `Add Route`; form submit `Create Route` or `Save Route`. |
| Primary CTA — Gateway Keys | `Create Gateway Key`; form submit `Generate Key` or `Save Gateway Key`. |
| Primary CTA — Models & Pricing | `Sync Prices Now`; price form submit `Save Price`. Search is labeled `Search models`. |
| Primary CTA — Error Rules | `Add Rule`; test action `Classify Sample`. |
| Empty state heading/body | Providers: `No providers yet` / `Add an upstream provider to start routing traffic.` API Keys: `No API keys match the current filter` / `Change or clear the filters, or add keys to a provider.` Gateway Keys: `No gateway keys created yet` / `Create a key to let a client connect to this gateway.` Routes: `No routes configured` / `Add a route to define model matching and provider failover.` Models: keep separate messages `No models discovered yet` / `Fetch a model catalog from a provider.` and `No model prices configured yet` / `Add model prices to enable automatic cost tracking.` Error Rules: `No error rules configured` / `Add a rule to classify provider responses.` |
| Error state | For a failed initial resource load, show `Couldn't load {resource}. Check that the gateway is running, then retry.` For a failed save, show `Couldn't save {resource}. Your edits are still available. Check the gateway response, then try again.` Keep the gateway's field and operation details visible when actionable; do not replace them with a success toast. |
| Provider delete confirmation | Title `Delete provider?`; body `Delete provider "{name}" and all its API keys? This cannot be undone.` Actions `Delete provider` and `Keep provider`. |
| Upstream key delete confirmation | Title `Delete API key?`; body `Delete API key "{alias or key hint}"? This cannot be undone.` Actions `Delete API key` and `Keep key`. |
| Route delete confirmation | Title `Delete route?`; body `Delete route "{name}"? This cannot be undone.` Actions `Delete route` and `Keep route`. The default route exposes no delete action. |
| Gateway key revocation confirmation | Title `Revoke gateway key?`; body `Revoke and delete gateway key "{name}"? Clients using it will lose access.` Actions `Revoke key` and `Keep key`. |
| Error rule delete confirmation | Title `Delete error rule?`; body `Delete this error classification rule?` Actions `Delete rule` and `Keep rule`. Provider drop-list entries show `Managed in Provider` and cannot be edited or deleted here. |
| One-time gateway secret | `New Gateway Key Created (shown once)` and `Copy Key`. State that the secret cannot be viewed again after leaving the creation result. |

Destructive confirmation uses an AlertDialog with a safe initial focus, an explicit cancel action, no backdrop dismissal, and success only after gateway confirmation. Removing a provider from an unsaved failover form is reversible and does not need a confirmation dialog.

## View Contracts

### Providers (`#/providers`)

- Focal point is the provider list and `Add Provider`. Show provider name/type, enabled state, key count/runtime health, configured model/format hints, and row actions for `Models`, `Check Balances`, enable/disable, edit and delete. Include refresh and the successful zero-provider state.
- The create/edit dialog retains provider name, type, base URL, all wire formats, key selection strategy, protocol mode, model mapping, model allowlist, custom headers, timeout and stream idle milliseconds, max concurrency, circuit threshold, balance/recheck mode and fields, test model, auto-drop status/body rules, and initial API key/alias prefix options. Group less-used balance, recovery, headers, drop rules and circuit controls inside a labeled disclosure. Edit mode preserves existing values and does not silently expose stored key material.
- Keep `Test` adjacent to the base URL and show the gateway's connection result, latency and failure details inline. `Models` and `Check Balances` expose pending and returned result/count, including unsupported balance checks. Disable unavailable actions when required fields or provider state prevent them. On save, show `Create Provider` / `Save Changes`, then reload and display the persisted provider.
- Deleting a provider uses the confirmation copy above because deletion also removes its API keys. Enable/disable is an immediate reversible action with a pending state and explicit resulting status.

### API Keys (`#/keys`)

- Keep provider and status filters at the start of the wrapping toolbar, followed by refresh and `Add Keys`. Use a named table for Provider / Key hint, Status, Priority / Weight / Concurrency, Balance, Details and Actions. Display aliases and key hints only, never stored secrets. Make cooldown, HTTP status/reason and in-flight count readable and text-labeled.
- Bulk-add dialog has provider, multiline API keys, optional alias prefix, weight default `1`, and max concurrency default empty/null (`inherit`), plus `Encrypt & Add Keys`. Preserve one-key-per-line or comma-separated input and report added and duplicate counts separately. Clear sensitive text after successful add and retain it after failure only as the existing form workflow requires; never echo it in feedback.
- Edit preserves alias, priority default `0`, weight default `1`, and nullable max concurrency. Per-row `Test`, `Check balance`, conditional `Recheck exhausted`, activation, edit and delete results remain associated with that key. Test displays gateway message and duration, balance displays amount or unsupported/error state, and recheck displays result/detail.
- Empty filtered results say `No API keys match the current filter` and offer filter changes. Distinguish initial no keys from filter-empty when data is available. Delete uses the confirmation contract above. Status changes are reversible and announce their new state.

### Routes (`#/routes`)

- Present each route as a flat section showing name, default marker, position, model patterns/catch-all state, and ordered provider chain with each provider's enabled state. Keep the precedence sentence visible: gateway key binding, then first matching model pattern by position, then default route.
- Create/edit includes route name, position default `10` (lower position first), multiline model glob patterns, and an ordered failover provider list. Preserve split-on-newline-or-comma pattern parsing and current empty values. The default route hides pattern editing and cannot be deleted. Show explicit key-binding-only routes distinctly from catch-all defaults.
- Use named buttons `Move {provider} up`, `Move {provider} down`, and `Remove {provider}` for keyboard ordering. Disable up/down at chain boundaries. Adding a provider removes it from available choices; removing/reordering changes the unsaved form only until `Create Route` or `Save Route`. Explain an empty chain as `No providers attached` and allow adding available providers. Save and reload to demonstrate persisted order and precedence.
- Route deletion uses the route confirmation contract. Do not offer delete for the default route.

### Gateway Keys (`#/gateway-keys`)

- Show a named table for name, non-secret prefix, route binding, rate/concurrency limits, enabled state, last use, and edit/revoke actions. Show unlimited/null values as `unlimited` or `∞` consistently; preserve `null` versus numeric value. Include all existing client setup examples for Claude Code / Anthropic SDK, OpenAI Codex CLI (Responses API), and OpenAI SDK / OpenCode.
- Create requires a key name, optional route binding defaulting to `Auto (match by model pattern → default)`, optional RPM and concurrency limits, and `Generate Key`. Edit retains route binding, nullable limits and enabled state. The generated plaintext is shown exactly once in a clearly named creation result with a copy action; it is not included in the persistent table or restored from subsequent reads. Copy snippets include the generated secret only while that one-time result is present; default example values remain clearly marked as examples.
- The empty table state leads to key creation while setup examples remain accessible. Revoke and delete uses the gateway-key confirmation contract and updates the list only after gateway success.

### Models & Pricing (`#/models`)

- Preserve the existing Models and Pricing views as accessible local tabs or equivalent labeled controls, with a clear selected state and keyboard activation. Models view provides search, discovered model name, provider availability, active mappings, observed upstream price match/candidate resolution and empty states for no discovered models or no mappings. Search filters visible rows without changing server data.
- Pricing view distinguishes catalog, override and effective values and preserves base and long-context tiers, sync source (`LiteLLM` or `OpenRouter`), last-sync timestamp, scanned catalog count and sync results. Show four supported manual fields—input, output, cache read and cache write—in USD per 1M tokens. Preserve decimal step `0.0001`, minimum `0`, empty values and existing null behavior. Render values as tabular numbers and identify provenance in text, not color alone.
- Keep price tables in a local horizontal scroll region with model names and price column headers. Model search and any view selection remain usable on phone. Sync shows `Syncing…`, blocks duplicate sync, and reports source, synced count and catalog entries scanned. Sync failure leaves previous prices visible with retry. Save reports the selected model's updated price and reloads effective values. A zero-price table shows the existing explanation and a next action.

### Error Rules (`#/rules`)

- Keep the interactive tester above the rules collection with provider context defaulting to global rules, HTTP status default `200`, optional Retry-After, editable sample JSON/SSE body, and `Classify Sample`. Display the returned action, matched rule/default fallback, cooldown when present, and reason together with textual labels.
- Rules list identifies Global or provider scope, priority, status-code ranges, body regex, note, action/cooldown, and enabled state. Preserve explicit rules as editable/deletable and provider drop-list entries as inherited/read-only with `Managed in Provider`. Create/edit keeps scope (global is an empty selection), priority default `100` (lower first), status code syntax and blank-any semantics, optional case-insensitive ReDoS-safe body regex, action, cooldown default `60` only for `RATE_LIMITED`, note and enabled-by-default. Preserve `cooldown_s: null` for other actions.
- Empty list gives the add-rule path while retaining the tester. Tester result and request failure are persistent and readable, not just a transient toast. Explicit rule deletion uses its confirmation contract.

## Responsive and Data States

| Surface | Required state and layout behavior |
|---------|------------------------------------|
| Provider, key and gateway-key collections | Labeled loading state preserves heading and columns; populated lists retain a usable row action area; zero records show the page-specific empty state; one and many records use the same scannable structure; refresh failure keeps previous rows and shows stale status; narrow screens use bounded horizontal table scrolling or a semantically equivalent compact row layout. |
| API key filters and model search | No results after filtering/search is distinct from no records. Keep active filters/search visible and provide a clear path to change or clear them. Long provider/model names wrap or expose their full value. |
| Provider, key, route, gateway-key, price and rule forms | Labels, defaults, units, valid bounds, nullable fields and validation remain visible. Preserve typed non-secret edits on failure, block duplicate submission, display inline server or field error, and focus the first invalid field. Passwords/API keys never appear in status copy. |
| Route chains and provider lists | Zero, one and many providers remain clear; provider position is explicit text. Long names wrap. Keyboard reordering controls remain present, named and boundary-disabled. |
| Model catalog and price resolution | Loading, failed subrequests, no discovered models, no mappings, ambiguous/no price match, and populated results each have explicit text status. Retain successful sections if another independent section fails. |
| Rule tester and result | Empty/unmodified sample, pending classification, returned match/default fallback, cooldown and server error are distinct. Long reason and response text wraps or scrolls within its own region. |
| Dialogs | At 320px width and short height, dialog body scrolls while title, cancel and primary action remain reachable. Escape and cancel discard unsaved changes; focus returns to opener. Destructive dialog cannot be dismissed by backdrop. |
| Long and unusual values | Long URLs, headers, key hints, glob patterns, regex, names, notes, error reasons, price model IDs and code snippets wrap or receive a local keyboard-accessible scroll/copy control. No text is clipped without an accessible way to inspect it. |

## UI Considerations

Applicable state considerations resolved: 94 covered (explicit), 0 backstop, 0 unresolved.

| Category | Element(s) | Status | Resolution / Reason |
|----------|------------|--------|---------------------|
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Provider collection | ✅ covered | Show labeled loading before empty; distinguish zero providers; retain rows on refresh failure; identify partial health and key data; keep row actions and wide rows reachable; show one or many providers with readable long URLs and names. |
| empty, loading, error, partial, long-text | Provider create/edit and diagnostics | ✅ covered | Start with labeled defaults and empty optional values; show validation, pending diagnostics, and inline gateway results or errors; retain edits on failure; keep URLs, mappings, headers, and advanced options inspectable. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Upstream key collection and filters | ✅ covered | Separate loading, no records, and filtered-empty states; retain key hints and runtime state, partial balance support, and prior rows on refresh error; keep filters, row actions, and wide tables reachable, with aliases and reasons readable for zero, one, or many records. |
| empty, loading, error, partial, long-text | Bulk-add and key-edit forms/diagnostics | ✅ covered | Keep labeled defaults, empty values, and nullable limits visible; report added and duplicate counts; show pending diagnostics and failures; retain non-secret edits; never render submitted key material in feedback. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Route collection and failover chains | ✅ covered | Show no routes and empty chains distinctly; retain default-route restrictions; identify partial provider data; expose ordering and reachable controls; wrap long patterns and provider names for zero, one, or many chain entries. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Route create/edit form and provider selection | ✅ covered | Preserve empty patterns and position defaults; show zero, one, or many selectable providers; keep ordering controls and long values reachable with disabled boundary states; communicate validation and save errors while retaining non-secret edits. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Gateway-key collection and examples | ✅ covered | Show zero keys without hiding examples; retain old rows on refresh error; keep wide data locally scrollable; distinguish null limits and absent last use; keep long names, row actions, and example code inspectable. |
| empty, loading, error, partial, overflow, long-text | Gateway-key form and one-time reveal | ✅ covered | Label nullable limits and route binding; preserve edits on failure; show the secret only in the successful creation result with copy feedback; keep long secrets and snippets available through local scrolling or copy. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Model search, mappings, prices and resolution | ✅ covered | Distinguish no discoveries, mappings, matches, and prices; show pending and scoped failures; preserve successful sections; identify ambiguity and provenance; keep long model names accessible in locally scrollable tables. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Pricing table, sync, and manual price form | ✅ covered | Distinguish zero, one, or many price rows and empty form values; preserve search/sync options, decimal defaults, units, and null semantics; show pending and scoped errors while retaining existing prices; keep price tiers locally scrollable and long values readable. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Error rule collection and tester result | ✅ covered | Distinguish explicit and inherited rules and tester fallback/match/error; retain successful data after partial failure; preserve zero, one, and many rows; wrap or locally scroll long reason text. |
| empty, loading, error, populated, partial, overflow, zero-one-many, long-text | Error rule form and tester inputs/results | ✅ covered | Preserve global/provider scope, defaults, blank-any and nullable cooldown semantics; distinguish zero, one, or many rule/tester results; show pending classification, validation, and operation failure; keep long regex, notes, samples, and reasons accessible. |
| empty, loading, error, partial, overflow, long-text | Shared dialogs and operation feedback | ✅ covered | Keep empty and partially completed forms labeled and editable; announce pending actions and retain safe edits on failure; keep title and essential actions reachable while the body scrolls; use persistent inline results, wrap or scroll long content, and restore focus. |

## Browser Acceptance

- Build the frontend before testing the embedded gateway. Use the real local Rust gateway with an isolated temporary SQLite database, disposable credentials and a fresh browser profile. Use same-origin admin endpoints and actual gateway responses. Do not use development/production data or expose credentials, CSRF values, upstream key bodies or generated secrets in evidence.
- At 320px, 768px and 1440px widths in light and dark themes, verify all six hashes, shell handoff, wrapped toolbar, forms, table overflow, focus and modal scroll. Check the 1024px shell transition and browser zoom. No primary action, row action, table heading, form value, or last dialog action may be unreachable.
- For each list view, verify initial loading, zero records, one record, multiple records, first-load failure, refresh failure retaining prior data, and narrow-screen overflow. Verify filtered-empty for API keys and search-empty for models.
- Against the gateway, create and read back a provider with representative non-default options; test connection, fetch models, check balances, edit, disable, re-enable, and confirm provider deletion including its keys. Verify submitted defaults, empty values and advanced options.
- Bulk-add upstream keys with duplicates, verify added/duplicate feedback and that secrets are absent from the list, edit alias/priority/weight/null concurrency, test, check balance, recheck, disable/enable, and confirm deletion. Check unsupported balance feedback and runtime status/hints.
- Create and edit a non-default route, vary model patterns/position, add providers, reorder by keyboard, remove a provider and save/read back the order. Verify default route pattern/delete restrictions and matching precedence remain intact. Cancel a deletion confirmation and verify no mutation.
- Create a gateway key with and without a route binding and limits. Copy the one-time secret, verify it is shown in the creation result only, reload and verify it cannot be recovered. Verify edit, disable, confirmation/cancellation of revocation, prefix/last-used display and all three setup examples.
- Search discovered models and verify provider availability, active mappings, price candidates and ambiguity. Sync LiteLLM and OpenRouter with existing options, inspect base and long-context catalog/override/effective tiers, save a manual USD-per-million override including nullable values, then reload and verify persisted provenance.
- Create global and provider-scoped error rules, edit, disable and delete an explicit rule, verify a drop-list rule is read-only, and exercise tester fallback, matching action, cooldown, reason and API failure with the existing inputs. Verify lower-priority ordering and `null` cooldown for non-rate-limit actions.
- For every save, toggle, diagnostic, sync and deletion, check pending/disabled state, one gateway request, result copy, and persisted readback when applicable. Verify field validation, failed mutation retains non-secret edits, keyboard focus, dialog focus containment/restoration and cancel behavior. Inspect status meaning and contrast in both themes and verify secret redaction.

## Registry Safety

| Registry | Blocks Used | Safety Gate |
|----------|-------------|-------------|
| None | None; first-party HeroUI npm packages only | Not applicable; no registry blocks are used. |

## Checker Sign-Off

- [x] Dimension 1 Copywriting: PASS
- [x] Dimension 2 Visuals: PASS
- [x] Dimension 3 Color: PASS
- [x] Dimension 4 Typography: PASS
- [x] Dimension 5 Spacing: PASS
- [x] Dimension 6 Registry Safety: PASS
- [x] Dimension 7 Inventory Provenance: PASS

**Approval:** approved 2026-12-10
