# Changelog

Notable changes to AI Relay Gateway are recorded here. This project follows [Semantic Versioning](https://semver.org/) and the [Keep a Changelog](https://keepachangelog.com/) format.

## [1.1.1] - 2026-12-18

### Fixed

- Retry transient upstream errors (`5xx`, `408`, network/timeout, SSE peek/empty-stream, body read errors) and short-lived `429` responses across failover rounds up to `max_attempts` and `request_timeout_ms` instead of stopping after a single error.
- Disable provider circuit-breaker isolation (`cb_failure_threshold = 0`) and retry-budget throttling (`retry_budget_percent = 0`) by default, with a migration (`0006`) updating existing providers and settings so intermittent upstream errors no longer trigger cooldown or half-open lockouts.
- Skip GitHub Actions Docker cache export on `pull_request` release runs where the cache token has no write scope.

## [1.1.0] - 2026-12-16

### Added

- Add gateway-key model mappings that route exact client model names or wildcard patterns to a selected provider and upstream model. Exact mappings take priority, exact client model names are listed by `/v1/models`, and unmapped requests continue through the key's configured route.
