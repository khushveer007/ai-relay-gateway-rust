---
status: testing
phase: 03-monitoring-and-administration
source: [03-VERIFICATION.md]
started: 2026-12-11T05:44:59Z
updated: 2026-12-11T05:44:59Z
---

## Current Test

number: 1
name: Overview refresh and range recovery
expected: |
  Compare Overview to live stats, health and key pools for empty and populated data. Keep the chart table open while traffic refreshes and while choosing another range. A delayed older response cannot replace the current range, and health and provider errors have independent retries.
awaiting: user response

## Tests

### 1. Overview refresh and range recovery
expected: Compare Overview to live stats, health and key pools for empty and populated data. Keep the chart table open while traffic refreshes and while choosing another range. A delayed older response cannot replace the current range, and health and provider errors have independent retries.
result: [pending]

### 2. Analytics chart data with a standalone screen reader
expected: Use a screen reader and keyboard to open and navigate Overview and Analytics chart data in both themes. The table names, full dates and categories, headers and units are announced, and measured zero can be distinguished from unavailable data. Compare the ranked provider values and shares to the charts.
result: [pending]

### 3. Live Logs history and request details
expected: Pause and resume, apply and clear filters, and retry an older page. Live-to-durable replacement keeps one row, an open disclosure and its focus. Expanded attempts, timing, usage and pricing match the gateway response.
result: [pending]

### 4. Provider Health probe, circuit reset and readback
expected: A real probe and circuit reset report their outcomes separately from readback failures. A closed circuit removes the reset action and leaves focus on the provider heading.
result: [pending]

### 5. Backup downloads and restore confirmation
expected: Download SQLite and encrypted JSON. The selected JSON requires explicit confirmation. Escape or Keep current configuration clears selection and leaves gateway configuration unchanged. A confirmed valid disposable export restores the configuration and reports counts.
result: [pending]

### 6. Maintenance and administration layout
expected: Run maintenance on the disposable gateway and compare the keyboard-readable report to the gateway response. A failed rerun retains the last successful result. Settings, audit and the restore dialog remain usable at phone width, including the short dialog viewport.
result: [pending]

## Summary

total: 6
passed: 0
issues: 0
pending: 6
skipped: 0
blocked: 0

## Gaps
