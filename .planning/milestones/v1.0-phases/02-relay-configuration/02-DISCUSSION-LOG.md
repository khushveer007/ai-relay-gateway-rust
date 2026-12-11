# Phase 2 — Relay Configuration Discussion Log

> Discussion record for human review. See `02-CONTEXT.md` for planning decisions.

- **Date** 2026-12-10
- **Phase** 02 — Relay Configuration
- **Areas discussed** Mobile data collections and API key diagnostics

## Area selection

The discussion offered mobile data collections, API key diagnostics, and the Models and Pricing selector. The operator agreed to focus on mobile data collections and key diagnostics.

## Mobile data collections

| Question | Options presented | Resolution |
|-----------|-------------------|------------|
| How should wide data appear on phones? | A horizontally scrolling table in a labeled region, or compact stacked rows. | The operator chose the horizontally scrolling table. |
| Should the identifying column stay visible during horizontal scroll? | Scroll the whole table, or pin the identifying column. | The operator asked for a recommendation. The agent chose to scroll the whole table to preserve usable width at 320px. |
| Where should row actions appear on phones? | Show all action buttons, or place secondary actions in an accessible More menu. | The operator asked for a recommendation. The agent chose the More menu, with a useful direct action where appropriate. |
| How should the table signal that it can scroll? | Show a short text cue, or rely on the existing scrollbar and touch scrolling. | The operator delegated the remaining decisions. The agent chose a text cue only when the table overflows. |

## API key diagnostics

The area selection offered results in the affected key's row details or in a separate result panel. Under the operator's delegation, the agent chose persistent results in the affected row, with the operation and return details labeled together.

## Agent discretion

The operator said “do what you think would be good.” The agent resolved the remaining presentation details, including using local HeroUI tabs for Models and Pricing as allowed by the approved contract.

## Deferred Ideas

None.
