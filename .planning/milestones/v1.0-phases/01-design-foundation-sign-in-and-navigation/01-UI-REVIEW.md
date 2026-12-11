# Phase 1 UI Review

Reviewed on 2026-12-10 against the [approved UI spec](01-UI-SPEC.md).

The review used the current source, the retained mobile captures, the recorded light and dark browser measurements, and the two operator-confirmed acceptance checks. The screenshots show the sign-in and drawer hierarchy. Color measurements come from the final browser report. [Browser evidence](01-BROWSER-EVIDENCE.md) · [UAT results](01-UAT.md)

## Pillar scores

| Pillar | Score | Finding |
| --- | --- | --- |
| Copywriting | 4/4 | Incorrect password, rate limiting, expiry, and sign-out failure each have distinct copy and a recovery action. |
| Visuals | 3/4 | The sign-in capture has one clear primary action and the drawer makes the current page easy to identify. The mobile menu and sign-out icons have accessible names but lack the hover and focus tooltips specified for icon-only commands. |
| Color | 4/4 | The shell uses HeroUI canvas and surface roles, with accent reserved for actions, current-route rails, and focus. The final browser report measured 4.81:1 for the sign-in button text and at least 3.38:1 for focus against the canvas. |
| Typography | 2/4 | The sign-in heading uses 16px where the contract specifies 24px. Mobile quick links use 11px where the navigation scale specifies 14px. |
| Spacing | 3/4 | The sign-in surface uses the specified 16px viewport gutter and 24px padding. Phone page padding is 14px and drawer rows have a 40px minimum height, below the specified 16px gutter and 44px touch target. |
| Experience design | 3/4 | UAT confirmed retryability and accessibility under zoom. During a session retry, the source unmounts the focused retry control until the request settles. |

**Overall** 19/24. The findings are advisory.

## Priority fixes

1. Keep the session retry control mounted and focused while the retry is pending. Give it a busy state and keep the request guard. [App.tsx](../../../../web/src/App.tsx#L271) · [Retry control](../../../../web/src/App.tsx#L399)
2. Apply the approved type scale to the sign-in heading and mobile navigation. Verify the 14px quick-link labels wrap at the narrow viewport. [Sign-in heading](../../../../web/src/App.tsx#L431) · [Mobile quick links](../../../../web/src/App.tsx#L568)
3. Give drawer links a 44px minimum target and use the 16px phone page gutter. Check that the drawer body continues to scroll independently with its footer visible. [Route link](../../../../web/src/App.tsx#L483) · [Page gutter](../../../../web/src/App.tsx#L549) · [Drawer body](../../../../web/src/App.tsx#L594)

## Detailed findings

### Copywriting

The password and connection messages tell the operator when to retry and what to check. The form keeps separate field and form error states, and successful sign-out has its own status message. [Sign-in handling](../../../../web/src/App.tsx#L313) · [Sign-out handling](../../../../web/src/App.tsx#L330) · [Sign-out notice](../../../../web/src/App.tsx#L438)

### Visuals

The original gateway mark and a full-width sign-in action give the form a clear hierarchy. The drawer capture shows a current-page rail, selected surface, and stronger label weight. The shared theme control provides a tooltip using its accessible name. The mobile header menu and sign-out controls can use the same tooltip pattern. [Sign-in capture](01-sign-in-mobile.png) · [Drawer capture](01-drawer-mobile.png) · [Mobile header](../../../../web/src/App.tsx#L530) · [Theme control](../../../../web/src/components/console-ui.tsx#L24)

### Color

Canvas is the dominant visual role, with surfaces for the sign-in card, navigation, and drawer. The current page and live connection states pair color with weight, text, or semantics. The static palette in `index.css` is scoped to legacy views and notifications. The recorded axe checks covered sign-in, Providers shell, and drawer in both themes. The known legacy Live Logs findings are assigned to Phase 3. [Shell tokens](../../../../web/src/App.tsx#L469) · [Legacy scope](../../../../web/src/index.css#L6) · [Browser observations](01-BROWSER-EVIDENCE.md#viewport-and-accessibility-observations) · [Review disposition](01-REVIEW-DISPOSITION.md)

### Typography

The root preserves the approved sans and monospace stacks. The sign-in title and supporting context use 16px and 12px against the specified 24px and 14px. In navigation, standard links use 14px, group labels and live status use 12px, and quick links use 11px. [Type scale](01-UI-SPEC.md#typography) · [Font stacks](../../../../web/src/index.css#L43) · [Sign-in text](../../../../web/src/App.tsx#L431) · [Navigation text](../../../../web/src/App.tsx#L469) · [Quick links](../../../../web/src/App.tsx#L568)

### Spacing

The 384px maximum sign-in width and 288px capped drawer width match the contract. Quick links have a 48px minimum height. The phone gutter and the drawer link height differ from the contract, as noted above. [Spacing scale](01-UI-SPEC.md#spacing-scale) · [Sign-in container](../../../../web/src/App.tsx#L425) · [Drawer width](../../../../web/src/App.tsx#L588)

### Experience design

The prior browser run exercised skip navigation, drawer close, Escape, routing, and focus return. UAT confirmed the remaining retry and accessibility checks. The source guard prevents duplicate retries, but the loading branch swaps out the retry button and restores its focus when a failure returns. Keeping it mounted during the request would preserve that focus throughout the wait. Shared form and confirmation components already expose guarded pending states. [Browser results](01-BROWSER-EVIDENCE.md#shell-and-session-results) · [UAT](01-UAT.md#tests) · [Retry and focus](../../../../web/src/App.tsx#L136) · [Shared form](../../../../web/src/components/console-ui.tsx#L294)

## Files reviewed

[Design guide](../../../../DESIGN.md) · [Phase spec](01-UI-SPEC.md) · [Shared components summary](01-02-SUMMARY.md) · [Shell summary](01-03-SUMMARY.md) · [App.tsx](../../../../web/src/App.tsx) · [console-ui.tsx](../../../../web/src/components/console-ui.tsx) · [index.css](../../../../web/src/index.css)
