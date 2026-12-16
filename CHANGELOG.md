# Changelog

Notable changes to AI Relay Gateway are recorded here. This project follows [Semantic Versioning](https://semver.org/) and the [Keep a Changelog](https://keepachangelog.com/) format.

## [1.1.0] - 2026-12-16

### Added

- Add gateway-key model mappings that route exact client model names or wildcard patterns to a selected provider and upstream model. Exact mappings take priority, exact client model names are listed by `/v1/models`, and unmapped requests continue through the key's configured route.
