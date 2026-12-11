# 04-01 Parity Evidence (QA-04)

Recorded: 2026-12-11

## Baselines

There are two baselines on purpose. fb4d82b is the commit before the milestone, and the backend must be untouched across the whole console milestone. 3500a55 is the start of Phase 4: web/src/lib and routes.tsx legitimately changed in Phases 1-3, and only Phase 4 must leave them alone.

### `git diff --stat fb4d82b -- src migrations Cargo.toml Cargo.lock`

```
(empty)
```

### `git diff --stat 3500a55 -- web/src/lib web/src/routes.tsx web/src/pages`

```
(empty)
```

### `git diff 3500a55 -- web/package.json`

Only clsx and tailwind-merge were removed. The React 19, TypeScript, Vite and Tailwind v4 pins are unchanged.

```diff
   "dependencies": {
     "@heroui/react": "3.2.9",
     "@heroui/styles": "3.2.9",
-    "clsx": "^2.1.1",
     "lucide-react": "^0.511.0",
     "react": "^19.1.0",
     "react-dom": "^19.1.0",
-    "recharts": "^2.15.3",
-    "tailwind-merge": "^3.2.0"
+    "recharts": "^2.15.3"
   },
```

The recharts line shows as changed only because of the trailing comma. Its version is unchanged.

### `git diff 3500a55 -- web/src/App.tsx`

The only change is the import line.

```diff
-import { useToast } from '@/components/ui';
-import { ThemeCommand, type ThemeMode } from '@/components/console-ui';
+import { ThemeCommand, type ThemeMode, useToast } from '@/components/console-ui';
```

### Zero importers: `grep -rnE "components/ui['\"]" web/src`

```
(no output, exit 1)
```

`web/src/components/ui.tsx` was deleted after this check (D-03).

## Toast Decision (D-01/D-02)

I chose the D-02 fallback, a minimal provider in `console-ui.tsx`. I rejected HeroUI's native toast because:

- its 4000ms default doesn't match the legacy fixed 4200ms;
- it pauses on hover, while the legacy toast never pauses;
- its live-region semantics may be assertive rather than polite, and I couldn't confirm which.

What stays the same:

- placement: `fixed bottom-20 left-4 right-4 sm:bottom-4 sm:left-auto sm:right-4 sm:max-w-sm`, with `gap-2`;
- `slice(-4)` plus the new message, so the 5 newest are shown;
- the 4200ms timer starts when a message is added;
- one `role=status aria-live=polite` wrapper;
- the `Dismiss notification` button;
- `clear()` still runs when auth leaves the signed-in state.

The tradeoff is that toasts still don't pause on hover, which matches the legacy behaviour.

What changes:

- the colours now use semantic tokens (`bg-surface`, `border-border`, `text-danger`, `text-success`) instead of red-950 and emerald-950 backgrounds;
- classes are built with template strings, without cn, clsx or tailwind-merge;
- the dismiss button now has `type="button"`.

## Contract Checklist

The views come from the `NAV_GROUPS` entries in `web/src/routes.tsx`: there are 12, as required. 04-03 fills in the Visual parity column.

| Row | Route | UI-SPEC section | Visual parity (04-03) |
|---|---|---|---|
| Sign-in | (signed out) | 01-UI-SPEC §Sign-In and Session; §Navigation and Responsive Layout | PASS: card, brand, theme toggle, required marker, primary action (light+dark, 320/768/1440; 04-03 shots) |
| View 1 | `#/overview` | 03-UI-SPEC §View Contracts → Overview (OPS-01) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 2 | `#/analytics` | 03-UI-SPEC §View Contracts → Analytics & Cost (OPS-02) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 3 | `#/logs` | 03-UI-SPEC §View Contracts → Live Logs (OPS-03, OPS-04) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 4 | `#/health` | 03-UI-SPEC §View Contracts → Provider Health (OPS-05) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 5 | `#/providers` | 02-UI-SPEC §View Contracts → Providers | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 6 | `#/keys` | 02-UI-SPEC §View Contracts → API Keys | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 7 | `#/gateway-keys` | 02-UI-SPEC §View Contracts → Gateway Keys | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 8 | `#/routes` | 02-UI-SPEC §View Contracts → Routes | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 9 | `#/models` | 02-UI-SPEC §View Contracts → Models & Pricing | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 10 | `#/rules` | 02-UI-SPEC §View Contracts → Error Rules | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 11 | `#/settings` | 03-UI-SPEC §View Contracts → Settings (OPS-06) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |
| View 12 | `#/backup` | 03-UI-SPEC §View Contracts → Backup & Restore (OPS-07, OPS-08) | PASS: shell, header, actions, table/cards and empty state match spec in light+dark; 320 mobile nav + table scroll checked on keys (04-03 shots) |

The shared contracts for every row are in 01-UI-SPEC §Theme, Legacy Styling and Shared States and §Per-View Contract Checklist, in 02-UI-SPEC §Responsive and Data States, and in 03-UI-SPEC §Shared Layout and Interaction.
