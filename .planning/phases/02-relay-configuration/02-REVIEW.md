---
phase: 02-relay-configuration
reviewed: 2026-12-11T00:05:10Z
depth: standard
files_reviewed: 10
files_reviewed_list:
  - web/src/App.tsx
  - web/src/components/console-ui.tsx
  - web/src/index.css
  - web/src/lib/api.ts
  - web/src/pages/ApiKeysPage.tsx
  - web/src/pages/ErrorRulesPage.tsx
  - web/src/pages/GatewayKeysPage.tsx
  - web/src/pages/ModelsPricingPage.tsx
  - web/src/pages/ProvidersPage.tsx
  - web/src/pages/RoutesPage.tsx
findings:
  critical: 6
  warning: 5
  info: 0
  total: 11
  necessity: 0
status: issues_found
---

# Phase 02 Code Review Report

**Reviewed:** 2026-12-11T00:05:10Z
**Depth:** standard
**Files Reviewed:** 10
**Status:** issues_found

## Summary

Reviewed the six relay configuration pages, their shared components, and their shell, styles, and API changes through `258256b`. Findings are based on source inspection against the phase UI spec, Rust endpoint contracts, and installed HeroUI behavior. The most consequential issues affect clearing a key limit, preserving stored configuration during unrelated edits, and concurrent price and rule updates.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: A saved upstream key cap cannot be cleared to inherit

**Classification:** BLOCKER  
**File:** `web/src/pages/ApiKeysPage.tsx:278-299`  
**Issue:** Clearing Max concurrency submits JSON `null`. Serde deserializes JSON `null` into the outer `None` of `Option<Option<i64>>`, and the handler interprets that as an omitted field and keeps the stored cap. The editor confirms the settings were saved and closes even when readback shows the requested cap change failed. The API already had this limitation before Phase 02. `src/admin/providers.rs:1118-1123`, `src/admin/providers.rs:1144-1148`  
**Fix:** Use a presence-aware deserializer on the backend, where a missing property preserves the existing cap and an explicit `null` clears it. Keep the editor open with a field error if readback shows a different cap from the requested value.

### CR-02: Changing base pricing can overwrite a concurrently updated long-context override

**Classification:** BLOCKER  
**File:** `web/src/pages/ModelsPricingPage.tsx:426-437`  
**Issue:** The editor exposes only base rates, yet sends the long-context rates from the snapshot taken on open. If another admin or API client updates long-context rates before Save Price, the backend upsert replaces them with the stale snapshot. Adding a price whose row was created after the list loaded sends an empty tier and can erase the new row's overrides. `src/admin/prices.rs:289-319`  
**Fix:** Give a base-only update an atomic backend path that preserves stored tier rates. Make Add Model Price use create-only semantics, or require an expected row version before replacing existing overrides.

### CR-03: Toggling a rule can restore stale classification settings

**Classification:** BLOCKER  
**File:** `web/src/pages/ErrorRulesPage.tsx:332-339`  
**Issue:** Enable and Disable resubmit the entire rule from the rendered row. The backend updates the scope, priority, status filter, regex, action, and cooldown in the same request. If a different tab or API client edits the rule after this tab loads the list, toggling enabled can silently restore the older classification behavior. `web/src/pages/ErrorRulesPage.tsx:58-68`, `src/admin/routing.rs:350-375`  
**Fix:** Use an atomic enabled-only patch that preserves the other rule fields. Apply optimistic concurrency to full rule edits if they also need protection against stale writes.

### CR-04: An unrelated provider edit can remove stored headers or mappings

**Classification:** BLOCKER  
**File:** `web/src/pages/ProvidersPage.tsx:101-107`  
**Issue:** Provider edit flattens both stored maps into text and always parses and sends them back. The parser drops empty values, skips rows beginning with `#`, and splits at the first delimiter. The API preserves empty header values and accepts arbitrary model-map keys, including IDs containing `=`. Saving only a provider name can therefore delete a valid header or change a model mapping. This parser behavior predates Phase 02. `web/src/pages/ProvidersPage.tsx:140-150`, `web/src/pages/ProvidersPage.tsx:344-366`, `src/admin/providers.rs:96-112`, `src/admin/providers.rs:546-555`  
**Fix:** Omit either map from a provider update when its input is unchanged. Give changed maps an unambiguous representation, such as distinct key and value fields, and handle empty values where the API permits them.

### CR-05: An unrelated route edit can split a stored glob into different patterns

**Classification:** BLOCKER  
**File:** `web/src/pages/RoutesPage.tsx:99-105`  
**Issue:** A comma is valid literal text within one pattern supplied through the API. The editor joins the stored array into a textarea and always splits it on commas or newlines on Save Route, including when only the name or provider chain changed. A previously accepted pattern such as `vendor,model` becomes two separate patterns and changes route matching. The textarea parser predates Phase 02. `web/src/pages/RoutesPage.tsx:166-176`, `src/admin/routing.rs:51-69`, `src/domain/model_map.rs:5-16`  
**Fix:** Reuse the original array when the pattern text is unchanged. Preserve comma-separated input and provide a way to edit a literal comma, such as escaped delimiters or an individual field for each stored pattern.

### CR-06: A model search hides other matches when one ID exactly matches

**Classification:** BLOCKER  
**File:** `web/src/pages/ModelsPricingPage.tsx:162-165`  
**Issue:** The presence of one exact case-sensitive ID changes search from a case-insensitive substring filter to exact-only. For a catalog containing `gpt-4o` and `gpt-4o-mini`, searching `gpt-4o` hides the second entry while searching `GPT-4O` shows both. Before Phase 02, both queries showed both entries.  
**Fix:** Apply the same case-insensitive substring predicate to every row. An exact match can be ordered first while preserving all matching rows.

## Warnings

### WR-01: Confirmed deletes can leave actionable rows in the list

**Classification:** WARNING  
**File:** `web/src/pages/GatewayKeysPage.tsx:185-189`  
**Issue:** Revoking a gateway key shows success after DELETE, but removing its row depends entirely on a following GET. If that read fails, the previously loaded enabled row and its Edit and Revoke actions return as active. Route deletion behaves the same way. A rule deletion also leaves the deleted row visible, with its actions disabled by the refresh error. `web/src/pages/GatewayKeysPage.tsx:70-73`, `web/src/pages/GatewayKeysPage.tsx:236-258`, `web/src/pages/RoutesPage.tsx:193-213`, `web/src/pages/ErrorRulesPage.tsx:203-207`  
**Fix:** Remove the known deleted item from the local collection once DELETE succeeds, then refresh the remaining data. Keep the refresh error scoped to the read.

### WR-02: A failed confirmation leaks its error into a different target

**Classification:** WARNING  
**File:** `web/src/components/console-ui.tsx:499-518`  
**Issue:** A failed confirmation sets internal `submissionError`. Cancel closes the overlay without clearing it. The provider, API key, gateway key, and route callers keep the component mounted across targets. After canceling a failed delete and opening a different row's dialog, the previous error is visible before any new request. `web/src/components/console-ui.tsx:531-539`, `web/src/pages/ProvidersPage.tsx:733-744`, `web/src/pages/ApiKeysPage.tsx:570-581`, `web/src/pages/GatewayKeysPage.tsx:338-350`, `web/src/pages/RoutesPage.tsx:353-365`  
**Fix:** Clear the internal error when closing, or remount the confirmation when the target changes. Keep the error visible while the failed attempt's dialog stays open.

### WR-03: Escape cannot dismiss an idle destructive confirmation

**Classification:** WARNING  
**File:** `web/src/components/console-ui.tsx:522-525`  
**Issue:** The backdrop explicitly disables keyboard dismissal throughout the confirmation, including before a request starts and after a failed request. The phase contract requires Escape to discard unsaved changes when safe and already requires a separate backdrop policy. `.planning/phases/02-relay-configuration/02-UI-SPEC.md:51`  
**Fix:** Keep backdrop dismissal disabled and make `isKeyboardDismissDisabled` depend on `confirmPending`. Add a keyboard check that Escape before confirmation restores focus to the opener.

### WR-04: Provider and API key form actions scroll out of view

**Classification:** WARNING  
**File:** `web/src/components/console-ui.tsx:419-429`  
**Issue:** The shared form nests Cancel and Submit below the fields in the scrolling modal body. The Providers and API Keys editors use this form without a modal footer. On short screens, opening Advanced options or scrolling through a key form can leave both explicit actions outside the visible body despite the sticky-action contract. `web/src/components/console-ui.tsx:456-464`, `web/src/pages/ProvidersPage.tsx:607-619`, `web/src/pages/ApiKeysPage.tsx:522-559`  
**Fix:** Place the actions in `Modal.Footer` and associate the submit button with the form ID, using the existing Routes and Gateway Keys implementation as the pattern.

### WR-05: Provider numeric controls accept values that save differently from what users entered

**Classification:** WARNING  
**File:** `web/src/pages/ProvidersPage.tsx:356-365`  
**Issue:** The advanced numeric controls omit the server's bounds and use `Number(value) || default` in the payload. A typed zero for circuit cooldown sends 60, and negative max concurrency reaches the server and is clamped to 0, which the console describes as uncapped. The save still reports success. The phase requires visible bounds and field validation. `web/src/pages/ProvidersPage.tsx:699-715`, `src/admin/providers.rs:566-599`  
**Fix:** Add matching field bounds and separate an intentionally blank input from a numeric zero. Surface and focus out-of-range fields before submitting. Keep the documented uncapped zero for max concurrency.

---

_Reviewed 2026-12-11T00:05:10Z_  
_Reviewer gsd-code-reviewer_  
_Depth standard_
