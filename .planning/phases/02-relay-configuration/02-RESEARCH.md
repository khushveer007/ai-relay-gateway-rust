# Phase 02 Relay Configuration Research

- **Researched** 2026-12-10
- **Domain** HeroUI console forms, collections, and existing Rust gateway contracts
- **Confidence** HIGH for repository contracts and isolated API probes. Browser acceptance is pending.

<user_constraints>

## User Constraints (from CONTEXT.md)

<!-- DATA_f6a51c92_START -->
### Locked Decisions

### Mobile data collections

- **D-01.** Keep wide tables as semantic tables on phones. Give each table a named, keyboard-reachable horizontal scroll region and let the entire table scroll together, including the identifying column. Retain the flat section layout for Routes and its keyboard-operable failover chain.
- **D-02.** Put secondary actions in an accessible **More** menu on phones where a row has multiple actions. Give the trigger a row-specific accessible name. Keep a commonly used action directly visible where it helps the workflow. Destructive actions use the approved confirmation dialog.
- **D-03.** Show a short **Scroll table horizontally** hint when the table overflows. Keep the hint by the scroll region so operators can find it on devices that hide scrollbars.

### API key diagnostics

- **D-04.** Show the latest Test, Check balance, or Recheck result in the affected key's Details cell. Label the operation and keep its pending state, returned details, or request error readable there. Track the result by key ID so a list refresh preserves its association. Use the key alias or hint when identifying the row to the operator.

### Models and Pricing

- **D-05.** Use local HeroUI tabs with keyboard navigation for the existing Models and Pricing views. Keep Models as the initial selection and keep the existing page hash.

### Agent discretion

The operator chose horizontal scrolling and delegated the remaining presentation decisions. The planner can choose the direct row action for each table, the overflow detection approach, and how diagnostic state is represented in the page.

### Deferred Ideas

None.
<!-- DATA_f6a51c92_END -->

</user_constraints>

## Project Constraints (from AGENTS.md)

- Read `DESIGN.md` before console UI work. Use the existing HeroUI default light and dark themes, semantic tokens, compounds and accessible focus behavior. [VERIFIED: AGENTS.md:5-7] [VERIFIED: DESIGN.md:13-43] [VERIFIED: DESIGN.md:110-125]
- Keep network awaits outside held locks and database transactions. Preserve ArcSwap and RAII provider/key permits, pre-commit SSE failover only, and the ban on retrying `CLIENT_ERROR`. The phase uses existing gateway handlers and runtime behavior. [VERIFIED: AGENTS.md:29-34]
- Keep API keys, passwords, session tokens, Authorization and prompts out of logs. Preserve unknown JSON and multipart file parts, keep SSRF protection enabled by default, and opt into private upstreams only in local mock fixtures. Use a new numbered migration for any future change to a released schema and keep provider defaults, protection for large image payloads, and WireFormat upgrade compatibility aligned. [VERIFIED: AGENTS.md:23-39]
- Build the web assets before an embedded binary. Releases are made by GitHub Actions only, via qualifying PR labels `release:patch`, `release:minor`, `release:major`, the `Release` workflow dispatch with `bump` or `version`, or a `v*` tag. Run `npm run typecheck` and `npm run build` in the frontend and use `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `cargo bench --no-run` for Rust verification. [VERIFIED: AGENTS.md:37-53]

## Summary

Follow the approved six-view contract and the roadmap's three pairs. Build the first pair around the Phase 1 console compositions and reuse the responsive table, inline feedback and overlay behavior in the remaining pairs. Remove the legacy CSS scope from a route when its view migrates so its HeroUI controls and portals share the document theme. [VERIFIED: .planning/ROADMAP.md:49-73] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:43-52] [VERIFIED: web/src/App.tsx:549-565] [VERIFIED: web/src/index.css:1-32]

Two contract edges need explicit plan checks. The current price editor calls `api.post('/prices/import'`, which writes catalog values. The existing `.route("/prices/override", put(override_price))` supports the required manual overrides and replaces the whole base and tier override objects. Upstream-key edit sends `max_concurrency: editMaxConc.trim() ? Number(editMaxConc) : null`, and a disposable gateway confirmed that this null leaves a prior numeric cap in place. Validate actual readback and keep null distinct from zero. [VERIFIED: web/src/pages/ModelsPricingPage.tsx:118-132] [VERIFIED: src/admin/prices.rs:23-32] [VERIFIED: src/admin/prices.rs:290-324] [VERIFIED: web/src/pages/ApiKeysPage.tsx:100-109] [VERIFIED: src/admin/providers.rs:1117-1148] [VERIFIED: isolated API probe below]

**Primary recommendation** Use typed page-owned drafts and the existing same-origin client. Verify each migrated view against a fresh embedded gateway with temporary SQLite state, deterministic local upstream fixtures, and separate checks for live pricing sources. [VERIFIED: web/src/lib/api.ts:299-366] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:185-196]

## Architectural Responsibility Map

| Capability | Primary tier | Secondary tier | Rationale |
|---|---|---|---|
| Tables, filters, tabs, responsive layout, keyboard/focus | Browser / Client | — | Retain page-local state, reuse `ConsoleDataRegion` and shared primitives. [VERIFIED: web/src/components/console-ui.tsx:113-251] |
| Configuration, diagnostics, mutation validation | API / Backend | Database / Storage | Axum handlers own accepted values, upstream calls and persistence. The browser shapes drafts and displays returned results. [VERIFIED: src/admin/providers.rs:278-375] [VERIFIED: src/admin/routing.rs:41-69] |
| Failover and classification | API / Backend | Database / Storage | Backend reads SQLite's ordered snapshot and filters the chain and matching rules. [VERIFIED: src/db/mod.rs:75-98] [VERIFIED: src/domain/routing.rs:5-45] [VERIFIED: src/domain/error_rules.rs:194-292] |
| Pricing and upstream model provenance | API / Backend | Database / Storage | Sync, override merge and match resolution already reside on the server. [VERIFIED: src/admin/prices.rs:40-157] [VERIFIED: src/background/mod.rs:610-708] |
| Embedded console build | Static assets | API / Backend | `#[folder = "web/dist/"]` supplies the HTML and assets to the Rust server. [VERIFIED: src/static_assets.rs:6-25] |

<phase_requirements>

## Phase Requirements

| ID | Description | Research support | Source |
|---|---|---|---|
| CONF-01 | An admin can create, edit, enable, disable, and delete providers through the existing workflows, retaining all wire formats, protocol and key strategy, model mapping and allowlist, balance and recovery, timeouts, concurrency and circuit controls, usage, headers, drop rules, and initial key options. | Provider form and readback | [VERIFIED: .planning/REQUIREMENTS.md:23-23] |
| CONF-02 | An admin can test a provider connection from its form, fetch available models, and check provider balances with the existing responses and status feedback. | Local upstream HTTP fixtures | [VERIFIED: .planning/REQUIREMENTS.md:24-24] |
| CONF-03 | An admin can filter upstream keys by provider and status, bulk-add keys with duplicate feedback, edit alias, priority, weight and concurrency, activate or disable keys, test, check balances, recheck, and delete them. Existing key hints, runtime status, and secret handling are preserved. | Nullable cap semantics and row-scoped results | [VERIFIED: .planning/REQUIREMENTS.md:25-25] |
| CONF-04 | An admin can inspect and create, edit, or delete routes where supported. They can set model patterns and route position and add, reorder and remove providers from the failover chain using a keyboard. Default-route restrictions and route precedence are preserved. | Ordered chain, bound/pattern/default traffic | [VERIFIED: .planning/REQUIREMENTS.md:26-26] |
| CONF-05 | An admin can create, edit, disable, and revoke gateway keys with optional route binding, rate and concurrency limits. The generated secret remains a one-time reveal with a copy action. Prefix, status, last use, and Claude Code, Codex, OpenAI SDK and OpenCode examples remain available. | One-time reveal and verified client authentication | [VERIFIED: .planning/REQUIREMENTS.md:27-27] |
| CONF-06 | An admin can browse and search discovered models, see provider availability and active mappings, and inspect observed upstream model price matches and candidates. | Independent data sections and explicit resolution states | [VERIFIED: .planning/REQUIREMENTS.md:28-28] |
| CONF-07 | An admin can browse catalog, override, and effective pricing, including base and long-context tiers, sync LiteLLM or OpenRouter with the existing options, and save supported manual price overrides using USD per million tokens. | Existing override endpoint and deterministic price setup | [VERIFIED: .planning/REQUIREMENTS.md:29-29] |
| CONF-08 | An admin can inspect explicit and provider drop-list rules, create, edit, enable, disable and delete explicit global or provider-scoped rules, and test error classification with existing check inputs and results. | Read-only drop-list mapping and classifier fixtures | [VERIFIED: .planning/REQUIREMENTS.md:30-30] |

</phase_requirements>

## Standard Stack

| Existing tool | Exact lock or manifest evidence | Use |
|---|---|---|
| HeroUI React and Styles | `"@heroui/react": "3.2.9"`, `"@heroui/styles": "3.2.9"` [VERIFIED: web/package.json:12-15] | Shared compositions and the package's native form, disclosure, overlay and tab compounds. |
| React and React DOM | `"version": "19.3.1"` in both package entries [VERIFIED: web/package-lock.json:2656-2659] [VERIFIED: web/package-lock.json:2720-2724] | Existing state, effects and rendering. |
| React Aria Components | `"version": "1.23.0"` [VERIFIED: web/package-lock.json:2693-2699] | HeroUI's interaction layer. |
| Tailwind, TypeScript, Vite | `"version": "4.3.5"`, `"version": "5.9.3"`, `"version": "6.4.6"` [VERIFIED: web/package-lock.json:2928-2932] [VERIFIED: web/package-lock.json:2987-2995] [VERIFIED: web/package-lock.json:3064-3069] | Semantic utility styling, type checks and production build. |
| Rust gateway | `rust-version = "1.89"`, `axum = { version = "0.8", features = ["macros"] }`, `sqlx = { version = "0.8", default-features = false, features = ["runtime-tokio", "sqlite", "migrate", "macros"] }` [VERIFIED: Cargo.toml:1-6] [VERIFIED: Cargo.toml:21-40] | Existing server and SQLite fixture. |

Use the installed graph, which `npm --prefix web ls --depth=0` confirmed. Phase 1 recorded the reviewed HeroUI releases and timestamps on 2026-12-08. This phase requires no new package selection or install beyond restoring the checked-in lock with a clean install when needed. [VERIFIED: web/package-lock.json:763-794] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-02-SUMMARY.md:65-81]

## Architecture Patterns

### System Architecture Diagram

```mermaid
flowchart LR
  Admin["Operator opens a console view"] --> Client["HeroUI page, local draft and request state"]
  Client --> API["Existing authenticated admin client"]
  API --> Validate{"Axum session, CSRF and endpoint validation"}
  Validate -->|rejected| Feedback["Inline error or retry"]
  Validate -->|accepted| Handler["Existing admin handler"]
  Handler -->|configuration and readback| Store["SQLite and runtime snapshot"]
  Handler -->|diagnostic| Mock["Configured upstream"]
  Handler -->|pricing sync| Catalog["Public catalog endpoint"]
  Store --> Response["Typed gateway response"]
  Mock --> Response
  Catalog --> Response
  Response --> UI["Collection, result or one-time reveal"]
```

[VERIFIED: web/src/lib/api.ts:319-366] [VERIFIED: src/admin/mod.rs:267-361] [VERIFIED: src/admin/providers.rs:700-829] [VERIFIED: src/background/mod.rs:610-708]

### Shared component responsibilities

- Use `ConsolePageHeader`, `ConsoleFeedback`, `ConsoleDataRegion`, `ConsoleForm`, `ConsoleTextField`, `ConsoleModal`, `ConsoleConfirmDialog` and `ConsoleActionsMenu`. The data component already places `role="region"`, `aria-label={label}` and `tabIndex={0}` on `Table.ScrollContainer`. Extend that exact scroll container with conditional overflow hint and retain the row-header API. A resize/content observation should measure the region's scroll width after load, filtering and layout changes. Keep the whole table in a single scrolling region. [VERIFIED: web/src/components/console-ui.tsx:48-144] [VERIFIED: web/src/components/console-ui.tsx:173-231] [VERIFIED: web/src/components/console-ui.tsx:254-496] [VERIFIED: .planning/phases/02-relay-configuration/02-CONTEXT.md:16-34]
- Use a visible `More` label with a row-specific accessible name. The current menu sets the same `label` as visible text and exposes `id`, `label` and `variant` for items. Add only the visible/accessibility labels and disabled/action API the views need. Restore focus to the visible menu trigger after edit/confirm launched from a menu, and choose a stable list/toolbar focus destination if a confirmed delete removes its trigger. [VERIFIED: web/src/components/console-ui.tsx:462-496] [VERIFIED: .planning/phases/02-relay-configuration/02-CONTEXT.md:20-22] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:50-52]
- Keep validation and serialization page owned. The current `ConsoleTextField` does not pass min, max or step. Retain string drafts in HeroUI TextField/Input for nullable or decimal fields and pass through field constraints at the actual input. HeroUI NumberField's API declares `value` as `number` and `onChange` as `(value: number | undefined) => void`. Use an explicit adapter if electing that control. HeroUI Select's controlled `value` and `onChange` use selected keys and `ListBox.Item` IDs. Use named UI option IDs for blank global/auto controls with the existing server serialization at submit. [VERIFIED: web/src/components/console-ui.tsx:254-291] [CITED: https://heroui.com/docs/react/components/number-field] [CITED: https://heroui.com/docs/react/components/select]
- Independent reads must retain prior successes. Current route, key, model/price, and rule loaders batch via `Promise.all`. Keep load state per resource and let each independent response apply on success. Use scoped retry and preserve readback across pending mutations. Limit conflicting actions per row and keep operation results keyed by its stable resource ID. [VERIFIED: web/src/pages/RoutesPage.tsx:28-45] [VERIFIED: web/src/pages/ApiKeysPage.tsx:48-64] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:55-74] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:53-64] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:50-52]
- Confirmation handlers must return the actual mutation promise and throw on mutation failure. `ConsoleConfirmDialog` currently types `onConfirm: () => void` but uses `await onConfirm()`, closes when resolved, and otherwise retains the overlay. Keep pending, failure and cancellation states separate. The modal uses `scroll="inside"`, with a separate footer slot. Keep form actions in a reachable footer tied to the form submit, and verify cancel receives safe initial focus in destructive overlays. [VERIFIED: web/src/components/console-ui.tsx:337-372] [VERIFIED: web/src/components/console-ui.tsx:375-459] [CITED: https://heroui.com/docs/react/components/modal] [CITED: https://heroui.com/docs/react/components/alert-dialog]
- Move each migrated route outside `className="legacy-view min-w-0"` when its plan lands. That scope sets `--surface`, `--border`, `--muted`, `--accent` and focus outside the HeroUI defaults. Keep the Phase 1 route catalog, main focus, nav and theme owner. The six IDs are `'providers'`, `'keys'`, `'gateway-keys'`, `'routes'`, `'models'`, `'rules'`. Exercise the approved 16/24/32px gutters against the existing main padding `p-3.5` / `sm:p-6` / `lg:p-8`, especially the 320px phone. [VERIFIED: web/src/App.tsx:549-565] [VERIFIED: web/src/routes.tsx:49-57] [VERIFIED: web/src/index.css:6-32] [VERIFIED: web/src/index.css:47-70] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:43-50]

### Providers and API Keys (02-01)

| Item | Contract and planning implications |
|---|---|
| Provider options | Type IDs `"relay"`, `"openai"`, `"anthropic"`, `"openai-responses"`, `"custom"`. Wire values `"anthropic"`, `"openai-chat"`, `"openai-responses"`, `"openai-image-generation"`, `"openai-image-edit"`, all initially selected with at least one required. Strategies `"sequential"`, `"round_robin"`, `"weighted"`. Protocol `"passthrough"` or `"translate"`. Balance `"standard"`, `"custom"`, `"none"` and recheck `"auto"`, `"balance"`, `"manual"`. Create selects `provider_type: 'relay'`, `protocol_mode: 'passthrough'`, `key_strategy: 'sequential'`, `balance_mode: 'standard'` and `recheck_mode: 'auto'`. [VERIFIED: web/src/pages/ProvidersPage.tsx:75-104] [VERIFIED: web/src/pages/ProvidersPage.tsx:201-206] [VERIFIED: web/src/pages/ProvidersPage.tsx:440-449] [VERIFIED: web/src/pages/ProvidersPage.tsx:515-535] [VERIFIED: web/src/pages/ProvidersPage.tsx:585-606] [VERIFIED: src/db/models.rs:5-39] |
| Provider numbers and booleans | Defaults `timeout_ms: '60000'`, `stream_idle_timeout_ms: '90000'`, `max_concurrency: '0'`, `cb_failure_threshold: '5'`, `cb_cooldown_s: '60'`, `balance_divisor: '1'`, `recheck_hours: '6'`. Handler bounds respectively `.clamp(1_000, 300_000)`, `.clamp(5_000, 600_000)`, `.clamp(0, 10_000)`, `.clamp(1, 100)`, `.clamp(5, 3600)`, `.clamp(1e-9, 1e12)`, `.clamp(0.25, 720.0)`. Preserve `model_allowlist: false`, `parse_usage: true` and `enabled: true` defaults. [VERIFIED: web/src/pages/ProvidersPage.tsx:75-104] [VERIFIED: src/admin/providers.rs:340-375] |
| Provider payload and deletion | Parse mappings via `parseKeyValueLines(form.model_map_text, '=')` and headers via `parseKeyValueLines(form.extra_headers_text, ':')`. Form uses `balance_path: form.balance_path \|\| null`, `balance_field: form.balance_field \|\| null`, `test_model: form.test_model \|\| null`. Include `keys: form.keys` and `alias_prefix: form.alias_prefix \|\| undefined` on create. Creating automatically appends to default unless `body.add_to_default.unwrap_or(true)` is overridden. Delete also removes key rows, route attachments and provider rules. Provider drop lists accept statuses `validate_status_codes(codes_str, 400, 599)`, an optional literal message when a status filter exists, and generate `'INVALID_KEY'` / `'drop_list'`. [VERIFIED: web/src/pages/ProvidersPage.tsx:145-158] [VERIFIED: web/src/pages/ProvidersPage.tsx:234-274] [VERIFIED: src/admin/providers.rs:136-203] [VERIFIED: src/admin/providers.rs:450-468] [VERIFIED: src/admin/providers.rs:659-683] |
| Provider diagnostics | `"/providers/test-connection"` uses entered base URL/headers and first entered key, or looks up a stored provider key on edit. Handle semantic failure `"ok": false` and retain `"status"`, `"message"` and `"ms"` even if the request itself succeeded. `"/providers/{id}/fetch-models"` stores discoveries using a selected key. Bulk `"/providers/{id}/check-balances"` returns per-key `"key_id"`, `"supported"`, `"balance"`, `"error"`. Count checked and unsupported separately and handle numeric zero as a real balance. [VERIFIED: src/admin/providers.rs:26-51] [VERIFIED: src/admin/providers.rs:700-829] [VERIFIED: src/admin/providers.rs:979-1022] |
| Upstream key forms and status | Filter sentinel `'all'` for both filters and statuses `"active"`, `"rate_limited"`, `"exhausted"`, `"invalid"`, `"disabled"`. Bulk keys are newline/comma-separated, alias prefix optional, `weight: Number(weight) \|\| 1` and `max_concurrency: maxConc.trim() ? Number(maxConc) : null`. Edit adds `priority: Number(editPriority) \|\| 0`. Backend clamps weight `.clamp(1, 1000)`, concurrency `.clamp(0, 10_000)` and accepts manual `"active"` or `"disabled"`. Show `added` and `duplicates` separately. `.unwrap_or(provider.max_concurrency)` means null inherits, explicit zero is uncapped. Verify null on create or already-uncapped-with-inheritance edit and disclose the numeric-to-null readback limit below. [VERIFIED: web/src/pages/ApiKeysPage.tsx:29-46] [VERIFIED: web/src/pages/ApiKeysPage.tsx:77-124] [VERIFIED: web/src/pages/ApiKeysPage.tsx:183-196] [VERIFIED: src/admin/providers.rs:73-93] [VERIFIED: src/admin/providers.rs:844-877] [VERIFIED: src/admin/providers.rs:1118-1189] [VERIFIED: src/proxy/forward.rs:455-457] |
| Upstream key diagnostics | Test `{ ok: boolean; ms: number; message: string }`, balance `{ supported: boolean; balance: number \| null; error?: string }`, and recheck `{ result: string; detail: string }`. Recheck is offered for `'exhausted'`. Use stable key IDs for pending and latest results, render alias or hint, and retain cooldown, HTTP reason, balance and in-flight readback. Backend recheck returns `"skipped"`, `"reactivated"` or `"still_exhausted"`. [VERIFIED: web/src/pages/ApiKeysPage.tsx:128-161] [VERIFIED: web/src/pages/ApiKeysPage.tsx:246-272] [VERIFIED: src/background/mod.rs:229-342] [VERIFIED: web/src/lib/api.ts:9-28] |

### Routes and Gateway Keys (02-02)

- Route form starts `setPosition('10')`, sends `position: Number(position) || 0`, `model_patterns` as trimmed newline/comma tokens, and `provider_ids: providerIds` as ordered numeric IDs. Server preserves first occurrence and writes chain position from index, trims names up to 60 bytes and clamps `body.position.clamp(0, 100_000)`. Default hides pattern editing, rejects delete and comes seeded with `VALUES ('default', '[]', 1, 1000)`. A blank nondefault pattern list requires key binding. Deleting a custom route resets affected keys with `UPDATE gateway_keys SET route_id = NULL WHERE route_id = ?`. [VERIFIED: web/src/pages/RoutesPage.tsx:47-97] [VERIFIED: web/src/pages/RoutesPage.tsx:168-207] [VERIFIED: src/admin/routing.rs:41-69] [VERIFIED: src/admin/routing.rs:123-151] [VERIFIED: src/admin/routing.rs:168-199] [VERIFIED: migrations/0001_init.sql:248-249]
- Match precedence is bound `gateway_key.route_id`, then nondefault matches in `ORDER BY position, id`, then `r.is_default`. Candidate providers follow `route.provider_ids` and are filtered by enabled state, supported wire/translation, and model allowlist. Give each move or remove button a provider-specific label, disable boundary moves, and assert saved order via readback and normal relay traffic. [VERIFIED: src/domain/routing.rs:5-45] [VERIFIED: src/db/mod.rs:83-89] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:127-132]
- Gateway key name, optional `route_id`, `rpm_limit` and `max_concurrency` are sent as numeric values or explicit null. Legacy limit inputs use `min={1}`. Gateway normalizes numeric values less than or equal to zero to null with `.filter(|&v| v > 0)`, unlike provider/key caps. Edit sends `enabled`, default true. Create returns `Json(json!({ "id": id, "key": key }))` once and stores hash and prefix. Show the secret only in transient result state and clear it when that result is dismissed or its page/session is left. Table readback lists prefix, binding, limit, enabled and last use. The three snippets retain `ANTHROPIC_BASE_URL`, `ANTHROPIC_AUTH_TOKEN`, `wire_api = "responses"`, `OPENAI_BASE_URL`, `OPENAI_API_KEY` and placeholder `'sk-gw-your-gateway-key'`. [VERIFIED: web/src/pages/GatewayKeysPage.tsx:54-113] [VERIFIED: web/src/pages/GatewayKeysPage.tsx:218-242] [VERIFIED: src/admin/routing.rs:448-545] [VERIFIED: web/src/lib/api.ts:101-111]

### Models & Pricing and Error Rules (02-03)

- Use HeroUI local tabs. Initial tab is `useState<'models' | 'pricing'>('models')` and the hash ID remains `'models'`. Continue merging discoveries from enabled providers and filtering client-side, plus showing active mappings. Display `upstream_model`, nullable `priced_model`, `match_type: 'pinned' | 'exact' | 'normalized' | 'ambiguous' | 'none'` and `candidates: string[]` directly from the server. The server unions observed request logs, discovered models, mapping values and alias names before resolving prices. Both data endpoints return `"next_after"` and `const PAGE_LIMIT: i64 = 50`. Account for the server cursor if the plan requires complete browse coverage and keep search scope honest. [VERIFIED: web/src/pages/ModelsPricingPage.tsx:35-46] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:81-93] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:170-258] [VERIFIED: web/src/routes.tsx:49-57] [VERIFIED: web/src/lib/api.ts:284-289] [VERIFIED: src/admin/prices.rs:20-33] [VERIFIED: src/admin/prices.rs:83-157] [CITED: https://heroui.com/docs/react/components/tabs]
- Prices already return `"catalog_base"`, `"override_base"`, `"effective_base"`, `"catalog_tier"`, `"override_tier"` and `"effective_tier"`. Tier state is `'base' | 'supported' | 'unsupported'`. Retain the threshold and text provenance. Manual fields are `input`, `output`, `cache_read` and `cache_write`, with `step="0.0001" min={0}`. Convert with `Math.round(n * 1_000_000)`. Blank sends null and inherits the catalog, explicit zero overrides it. The rate API accepts 0 through `MAX_RATE_PICO: i64 = 1_000_000_000`. Use actual override draft values and keep the existing tier override fields in the current model's request. The price editor for a new model needs an empty override tier. Separate catalog value hints from the editable override so a save cannot copy unchanged catalog values into overrides. [VERIFIED: web/src/lib/api.ts:266-282] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:22-33] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:385-401] [VERIFIED: src/admin/prices.rs:59-79] [VERIFIED: src/admin/prices.rs:176-192] [VERIFIED: src/admin/prices.rs:290-324] [VERIFIED: src/domain/pricing.rs:8-37]
- Preserve sync options `'litellm' | 'openrouter'`, initially `'litellm'`, and `useState(true)` for include flagship models. POST `'/prices/sync'` with `source: syncSource` and `include_popular: includePopular`. The returned report has `source`, `synced`, `observed_models`, `total_catalog_entries` and `synced_at`. Read back source and timestamp. The server updates catalog fields and leaves overrides intact. [VERIFIED: web/src/pages/ModelsPricingPage.tsx:39-46] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:95-115] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:275-293] [VERIFIED: src/background/mod.rs:21-32] [VERIFIED: src/background/mod.rs:617-708]
- Rule action values `'EXHAUSTED' | 'INVALID_KEY' | 'RATE_LIMITED' | 'UPSTREAM_ERROR' | 'CLIENT_ERROR'` and origins `'rule' | 'drop_list'` come from typed DTOs. Edit scope blank serializes `provider_id: providerId ? Number(providerId) : null`, while test default `useState('0')` sends `provider_id: Number(testProviderId) || 0`. Create defaults priority `'100'`, enabled `true`, action `'RATE_LIMITED'` and cooldown `'60'`, with `cooldown_s: action === 'RATE_LIMITED' ? Number(cooldownS) || 60 : null`. Preserve empty code/filter fields, trimmed optional regex and note. Backend requires at least a status filter or regex, allows `"402"`, `"401,403"`, `"500-599"` examples, enforces trimmed regex length `2000`, and permits priority `.clamp(0, 100_000)`, whereas current JS `Number(priority) || 100` maps typed zero to 100. Preserve existing fallback or explicitly call out correcting zero as part of preserving supported edit values. [VERIFIED: web/src/lib/api.ts:1-7] [VERIFIED: web/src/lib/api.ts:88-99] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:32-49] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:73-108] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:136-150] [VERIFIED: src/admin/routing.rs:252-294]
- Rule tester posts to `'/rules/test'` with status default `200`, JSON/SSE sample text and nullable Retry-After. Present returned `action`, `rule_id`, `cooldown_s` and `reason` together. Enabled rules are sorted `ORDER BY (provider_id IS NULL), priority, id`, then filtered for the selected provider. A blank status filter can match embedded 2xx if the regex matches. A nonempty filter bypasses 2xx, and a valid Retry-After overrides configured cooldown for a rate-limit match. Keep drop-list entries read-only with `Managed in Provider`. [VERIFIED: web/src/pages/ErrorRulesPage.tsx:136-150] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:280-284] [VERIFIED: src/admin/routing.rs:297-307] [VERIFIED: src/admin/routing.rs:424-443] [VERIFIED: src/db/mod.rs:91-95] [VERIFIED: src/domain/error_rules.rs:224-275]

## Don't Hand-Roll

| Problem | Reuse |
|---|---|
| Focus trapping, menu navigation, disclosure and local tabs | Native HeroUI compounds and the console wrappers. [VERIFIED: web/src/components/console-ui.tsx:337-496] [CITED: https://heroui.com/docs/react/components/disclosure] [CITED: https://heroui.com/docs/react/components/tabs] |
| Admin auth, error normalization and JSON CSRF | `api.get`, `api.post`, `api.put`, `api.del` and `ApiError` through the existing client. [VERIFIED: web/src/lib/api.ts:291-297] [VERIFIED: web/src/lib/api.ts:319-366] |
| Route selection, rule matching, price resolution and effective tier merge | Existing server responses and implementation. Frontend owns rendering and drafts. [VERIFIED: src/domain/routing.rs:5-45] [VERIFIED: src/domain/error_rules.rs:194-292] [VERIFIED: src/domain/pricing.rs:259-310] [VERIFIED: src/admin/prices.rs:59-79] |

## Runtime State Inventory

| Category | Baseline and action |
|---|---|
| Stored data | Existing providers, credentials, routes, rules, client keys and prices load from the same SQLite snapshot. Exercise pre-existing rows and nulls in the isolated fixture. The redesign needs no data migration. [VERIFIED: src/db/mod.rs:75-105] |
| Live service config | Upstream catalogs, models and balances are runtime data. Use disposable configured upstreams, and exercise the real public catalog selectors separately. [VERIFIED: src/admin/providers.rs:700-829] [VERIFIED: src/background/mod.rs:617-666] |
| OS-registered state | Production service/release registration is outside Phase 02's client scope. Launch and tear down an isolated foreground fixture or unpublished local container. [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:11-13] [VERIFIED: Dockerfile:29-46] |
| Secrets and environment | Leave production environment and data alone. Supply disposable `"DATABASE_PATH"`, `"ENCRYPTION_KEY"`, `"ADMIN_PASSWORD_HASH"` and opt-in `"ALLOW_PRIVATE_UPSTREAMS"` to the fixture. [VERIFIED: src/config.rs:46-66] [VERIFIED: src/config.rs:90-95] |
| Build artifacts | A previously compiled gateway can serve stale assets. Rebuild the frontend before compiling the local test binary. Verify the served HTML and each referenced asset by bytes. [VERIFIED: web/package.json:6-10] [VERIFIED: Dockerfile:7-17] [VERIFIED: src/static_assets.rs:6-25] |

## Common Pitfalls

1. **Nullable draft versus persisted value.** The current `Option<Option<...>>` update bodies use normal deserialization. An isolated baseline probe observed provider `PUT` with null retained `{"test_model":"model-x","balance_path":"/balance","balance_field":"data.credit"}`, whereas sending empty strings returned `{"test_model":null,"balance_path":null,"balance_field":null}`. Upstream key edit with null after a numeric cap returned `{"max_concurrency":4,"alias":"edited"}`. Treat the key case as an existing server limitation and verify what actually persisted. For provider clearing, the server already supports an empty string on edit if the plan explicitly adopts that serialization. Preserve the existing create null semantics, and distinguish provider intent from key-cap limitations. [VERIFIED: src/admin/providers.rs:278-306] [VERIFIED: src/admin/providers.rs:558-578] [VERIFIED: src/admin/providers.rs:1117-1148] [VERIFIED: isolated API probe]
2. **Catalog imported in place of overrides.** Import upserts `catalog_base` and `catalog_tier`. The override endpoint upserts `override_base` and `override_tier`. Probe with `input: 0` and `output: null` read back effective values 0 and 6000000 behind catalog values 3000000 and 6000000. Omitting `tier` cleared a saved override and restored tier catalog input 9000000. Test manual save followed by catalog sync/readback. [VERIFIED: src/admin/prices.rs:231-249] [VERIFIED: src/admin/prices.rs:290-324] [VERIFIED: src/domain/pricing.rs:30-35] [VERIFIED: isolated API probe]

The nullable readback probe emitted these redacted values from the disposable gateway.

```text
provider PUT None -> {"test_model": "model-x", "balance_path": "/balance", "balance_field": "data.credit"}
provider PUT '' -> {"test_model": null, "balance_path": null, "balance_field": null}
key PUT null after saved 4 -> {"max_concurrency": 4, "alias": "edited"}
```
3. **Empty paths and health.** A new DB contains a default route and seeded editable rules. A disposable rules fixture can remove its seeded explicit rows through normal CRUD. Keep the default route in the real gateway and use a controlled empty-data presentation check only if that state itself needs demonstrating. For tester fallback, use HTTP `200` with a harmless sample such as `{}` that avoids seeded quota/auth/model regex rules, then a targeted provider/global rule. The default sample contains `insufficient_quota` and can match the seeded rule. [VERIFIED: migrations/0001_init.sql:248-266] [VERIFIED: web/src/pages/ErrorRulesPage.tsx:41-45] [VERIFIED: src/domain/error_rules.rs:224-292]
4. **Readback can mask operation outcomes.** A successful HTTP response may carry `"ok": false` or `"supported": false`. Keep the semantic result and allow a failed refresh to retain earlier data and show stale status. Validate the API key Details cell remains associated after reload of the list and after recheck changes the key's status. [VERIFIED: src/admin/providers.rs:738-779] [VERIFIED: src/admin/providers.rs:990-1022] [VERIFIED: .planning/phases/02-relay-configuration/02-CONTEXT.md:24-26]

## Code Examples

Use the installed HeroUI compound shape for the existing local tab IDs. The tab and panel IDs are verbatim `'models'` and `'pricing'`. The hash remains the console route catalog's `'models'` entry. [CITED: https://heroui.com/docs/react/components/tabs] [VERIFIED: web/src/pages/ModelsPricingPage.tsx:35-37] [VERIFIED: web/src/routes.tsx:56-57]

```tsx
<Tabs defaultSelectedKey="models">
  <Tabs.ListContainer>
    <Tabs.List aria-label="Models & Pricing">
      <Tabs.Tab id="models">Models<Tabs.Indicator /></Tabs.Tab>
      <Tabs.Tab id="pricing">Pricing<Tabs.Indicator /></Tabs.Tab>
    </Tabs.List>
  </Tabs.ListContainer>
  <Tabs.Panel id="models">{modelsContent}</Tabs.Panel>
  <Tabs.Panel id="pricing">{pricingContent}</Tabs.Panel>
</Tabs>
```

The payload shape follows `model: String`, `base: Option<RateFields>`, `tier: Option<RateFields>`. Use the four keys defined in `RateFields` and preserve saved tier overrides for the same model. [VERIFIED: src/admin/prices.rs:290-324] [VERIFIED: src/domain/pricing.rs:10-20]

```ts
await api.put('/prices/override', {
  model,
  base: {
    input: usdPerMillionToPico(inputRate),
    output: usdPerMillionToPico(outputRate),
    cache_read: usdPerMillionToPico(cacheReadRate),
    cache_write: usdPerMillionToPico(cacheWriteRate),
  },
  tier: existingPrice?.override_tier,
});
```

## State of the Art

| Baseline | Plan target |
|---|---|
| Page-wide legacy tokens and native browser confirms | Phase 1 HeroUI data, form and dialog compositions plus route-specific migration outside the legacy scope. [VERIFIED: web/src/App.tsx:549-565] [VERIFIED: web/src/pages/ProvidersPage.tsx:315-324] [VERIFIED: web/src/components/console-ui.tsx:375-459] |
| Pricing tab editing catalog imports | Existing gateway override endpoint with all three provenance views and readable match candidates. [VERIFIED: web/src/pages/ModelsPricingPage.tsx:118-132] [VERIFIED: src/admin/prices.rs:59-79] [VERIFIED: src/admin/prices.rs:290-324] |

## Environment Availability

| Dependency | Observed availability | Planning implication |
|---|---|---|
| Node/npm | `node --version` gave 22.22.1 and `npm --version` gave 10.9.4. Installed frontend tree passed `npm --prefix web ls --depth=0`. [VERIFIED: environment probe] | Use the current repo scripts and locked frontend packages. |
| Cargo/Rust | Host lookup returned `/bin/bash: line 1: cargo: command not found`. The cached Docker image `rust:1-bookworm` ran Cargo/Rust 1.100.1, above the manifest minimum. [VERIFIED: environment probe] [VERIFIED: Cargo.toml:1-6] | Use the pinned Docker build lineage or a suitable local toolchain when available. |
| Docker and fixture upstream | Direct Docker socket access denied. `sudo -n docker info --format '{{.ServerVersion}}'` returned 29.10.1. Python 3.14.4 available for a loopback mock. The local baseline gateway binary reported 1.0.0 and supported the disposable API probe. [VERIFIED: environment probe] | Build a new unpublished fixture from current assets for acceptance. Prior binary smoke covers behavior only. |
| Public sync sources | Both exact configured URLs returned HTTP 200 in shell probes. Test actual gateway sync for each source at execution, with deterministic seeded import fixtures for independent price display checks. [VERIFIED: src/background/mod.rs:21-23] [VERIFIED: HTTP probes against both URLs] | Live services and catalog entries can vary by run. |

## Phase Verification

The phase config sets `"nyquist_validation": false`. Use the approved browser acceptance and existing project checks. The named test cases exist in the repository. Phase 1 ran the targeted auth regression. [VERIFIED: .planning/config.json:23-29] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:185-196] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-BROWSER-EVIDENCE.md:28-35]

Baseline `npm --prefix web run typecheck` exited successfully during research. The Phase 02 browser checks and Rust regressions remain execution checks. [VERIFIED: local typecheck]

- Run `npm --prefix web run typecheck` then `npm --prefix web run build`. Set up a fresh local SQLite DB, disposable admin/client/upstream secrets and an isolated browser profile. Embed the fresh build, verify served bytes, and access the temporary gateway on loopback. Only the fixture gets `ALLOW_PRIVATE_UPSTREAMS=true` when it uses a private upstream. Under Docker use a temporary private network for the mock and publish the gateway only to loopback. [VERIFIED: web/package.json:6-10] [VERIFIED: src/static_assets.rs:6-25] [VERIFIED: src/config.rs:35-93] [VERIFIED: Dockerfile:7-17] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:185-196]
- Use `cargo test --test integration test_admin_auth_csrf_ssrf_and_persistence`, `cargo test --test integration test_routing_precedence_and_unknown_field_preservation`, `cargo test --test integration test_key_rotation_failover_and_client_error_no_retry` and `cargo test --test integration test_image_format_migration_and_default_provider_formats`. Use `cargo test --lib litellm_and_openrouter_catalog_parsers_extract_rates_and_tiers` and `cargo test --lib classifies_embedded_200_exhausted_and_retry_after`. These commands exercise existing Rust regression boundaries and supplement browser operation/readback checks. [VERIFIED: tests/integration.rs:189-193] [VERIFIED: tests/integration.rs:435-439] [VERIFIED: tests/integration.rs:946-950] [VERIFIED: tests/integration.rs:1367-1372] [VERIFIED: src/domain/pricing.rs:814-861] [VERIFIED: src/domain/error_rules.rs:357-398]
- Cover all six views at 320px, 768px and 1440px in both themes, the 1024px shell transition and manual zoom. Capture h1, focus, named reachable tables, final action column, dialogs at short height, conditional hint and state transitions. Throttle/abort only selected browser requests to the real gateway to check pending, first-load, partial and stale paths. Save/confirm checks need one request, persistent result, and persisted readback. Confirm cancel performs no mutation. Redact network bodies and secrets from evidence. [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:185-196]

| View | Isolated verification fixture and expected evidence |
|---|---|
| Providers | Offer local `"/v1/models"` returning `"data"` of objects with `"id"`, and a custom balance path returning a dot-path numeric value. Create nondefault settings with one disposable key, check form connection, fetch persisted discoveries, balance success/unsupported, toggle, edit, cancel/delete. Confirm its key and route attachment disappear on delete. [VERIFIED: src/upstream/mod.rs:132-169] [VERIFIED: src/upstream/mod.rs:196-238] [VERIFIED: src/admin/providers.rs:659-683] [VERIFIED: src/admin/providers.rs:700-829] |
| API Keys | Bulk-add repeated strings and verify added/duplicate counts. Use a text-format provider and catalog or explicit test model. A fixture `"/v1/chat/completions"` returning an HTTP 402 quota response can put a usable key into `"exhausted"` via the existing 402 rule. Keep `"manual"` recheck mode or isolate timing, then use a positive custom balance and run Recheck before another successful Test can activate it. Exercise unsupported with `"none"` and a separate healthy fixture. Read back `"reactivated"` and then active status, with the result attached to the same ID. [VERIFIED: src/upstream/mod.rs:304-372] [VERIFIED: src/admin/providers.rs:1262-1313] [VERIFIED: migrations/0001_init.sql:251-256] [VERIFIED: src/background/mod.rs:229-308] [VERIFIED: web/src/lib/api.ts:3-6] |
| Routes | Use local upstreams emitting distinct non-secret provider markers. Configure overlapping model patterns at different positions, a key-only route and default route. After keyboard reorder/remove and save, relay with one explicitly bound key, an auto key selecting the earlier matching route and an unmatched model falling back to default. Verify chaining by making the primary respond with a server error covered by `'UPSTREAM_ERROR'`. The existing integration test demonstrates bound, pattern and fallback probes. [VERIFIED: tests/integration.rs:190-329] [VERIFIED: src/domain/routing.rs:5-45] [VERIFIED: migrations/0001_init.sql:263-266] |
| Gateway Keys | Use browser forms for named positive limits and optional nulls, bound and auto keys. Retain a temporary client credential in memory only for a normal relay request and last-used evidence. Verify revoke/disable using an authenticated proxy request before and after the operation. Capture prefix and protective state, redact the create result and verify it cannot be recovered on reload. Check all three example texts/copy paths. [VERIFIED: src/admin/routing.rs:448-545] [VERIFIED: web/src/pages/GatewayKeysPage.tsx:99-138] [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:136-138,193-196] |
| Models & Pricing | Seed a small temporary catalog with existing `"/prices/import"`, supported tier with threshold/rates, and one existing tier override. Add discovered and mapped models. Build an ambiguity fixture from two differently prefixed/dated price records that normalize to the same family, with a third observed model in that family and no direct candidate hit. Verify lookup via `"/prices/models"` before the browser run. Run live `"litellm"` and `"openrouter"` sync separately with both checkbox values represented, then assert catalog and override readback, including explicit zero and null. [VERIFIED: src/admin/prices.rs:22-33] [VERIFIED: src/admin/prices.rs:194-249] [VERIFIED: src/domain/pricing.rs:152-201] [VERIFIED: src/domain/pricing.rs:204-310] [VERIFIED: src/background/mod.rs:617-708] |
| Error Rules | Create paired global/provider explicit rules, an inherited provider drop-list, and scoped samples with distinct priority and reason. Verify tester fallback with a harmless sample, explicit match, numeric Retry-After overriding cooldown, matching non-rate rule returning null cooldown, read-only inherited rule and rejected invalid regex. Keep first-load and mutation failures scoped and visible. [VERIFIED: src/admin/providers.rs:136-203] [VERIFIED: src/admin/routing.rs:252-307] [VERIFIED: src/domain/error_rules.rs:224-292] |

## Security Domain

Security enforcement is enabled by `"security_enforcement": true`. Use the Phase 1 ASVS v5.0.0 Level 1 coverage of validation, browser use, authentication/session/authorization, data protection and error handling for this phase's admin surfaces. [VERIFIED: .planning/config.json:48-55] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-BROWSER-EVIDENCE.md:46-51] [CITED: https://owasp.org/www-project-application-security-verification-standard/]

| Applicable categories | Standard control |
|---|---|
| V1/V2 encoding and validation | Render model names, notes, headers, reasons and diagnostics as text. Use existing Rust validation, classifier bounds and SSRF controls. Exercise malformed values via the approved UI against the isolated gateway. [VERIFIED: src/admin/providers.rs:96-110] [VERIFIED: src/admin/routing.rs:252-294] [VERIFIED: src/domain/error_rules.rs:23-38] |
| V3/V6–V8 browser, authentication, sessions and authorization | Reuse same-origin requests, in-memory CSRF, existing server route protections and session-expiry owner. Test destructive confirmation, auth/CSRF persistence and a read after logout/revoke where appropriate. [VERIFIED: web/src/lib/api.ts:299-366] [VERIFIED: src/admin/mod.rs:267-361] |
| V14/V16 data protection and handling | Display upstream alias/hint and gateway prefix, keep the generated secret local and transient with explicit copy, and redact recordings, logs, network evidence and error copy. Keep server hashing and encryption. [VERIFIED: web/src/lib/api.ts:9-28] [VERIFIED: src/admin/providers.rs:433-446] [VERIFIED: src/admin/routing.rs:464-509] [VERIFIED: AGENTS.md:33-36] |

## Assumptions Log and Open Questions

- [ASSUMED] An execution fixture can reach both public catalogs through the gateway's Rust HTTP client. Shell access to both configured endpoints succeeded. Confirm via actual sync during execution and use deterministic seeded data for the independent pricing-display assertions if egress fluctuates.
- Resolve the nullable key edit acceptance explicitly in the plan. The API readback probe establishes an existing numeric-to-null limitation. The phase contract preserves server behavior, so shared UI work should expose the actual persisted cap and avoid presenting a silent clear as success. Any backend repair has separate scope. [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:11-13] [VERIFIED: src/admin/providers.rs:1117-1148] [VERIFIED: isolated API probe]
- Preserve verified semantics for the default route and seeded rules in acceptance. An empty routes/rules response needs an explicitly constructed fixture if the acceptance checklist calls for it. [VERIFIED: migrations/0001_init.sql:248-266]

## Sources and Metadata

- **Primary** Repository frontend and Rust sources cited beside each finding, the approved Phase 1 and 2 design contracts, and the transient isolated API probe for nullable writes and pricing merge. Historical verification is identified as Phase 1 evidence. Transaction behavior in the probe used a prebuilt local gateway with fresh disposable SQLite state. [VERIFIED: .planning/phases/02-relay-configuration/02-UI-SPEC.md:4-8] [VERIFIED: .planning/phases/01-design-foundation-sign-in-and-navigation/01-03-SUMMARY.md:42-44]
- **Component APIs** Locked package documentation for Tabs, Select, NumberField, Table, Disclosure, Modal and AlertDialog, cross-checked against the corresponding official component pages. GSD's fetch plan selected Jina, which had no connected tool. The version-matched docs were available locally and the official URLs responded directly. [CITED: https://heroui.com/docs/react/components]
- **Confidence** HIGH for checked-in stack, architecture and verified API behavior. Confirm live catalog sync and browser acceptance in execution. No research-time browser or implementation changes.
