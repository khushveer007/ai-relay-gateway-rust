# 04-02 Packaging Evidence (QA-05)

Recorded: 2026-12-11. Revision: f1a95fc (not yet pushed).

## Gates

| Gate | Result |
|---|---|
| web: rm -rf node_modules && npm ci, typecheck, build | pass |
| cargo fmt --all -- --check | pass |
| cargo clippy --all-targets -- -D warnings | pass (only the known `hmac` unused-dependency manifest warning, present at fb4d82b, doesn't fail the build) |
| cargo test | pass (24 + 9) |
| cargo bench --no-run | pass |
| cargo build --release | pass (13,378,864 bytes) |
| git diff fb4d82b -- Cargo.toml | empty |

## Artifacts

| Artifact | Platform | Revision | Build | Smoke | Notes |
|---|---|---|---|---|---|
| Native binary | linux x86_64 | f1a95fc | pass | PASS (scripts/smoke-console.sh), secret grep clean | temp DATABASE_PATH, fresh secrets |
| Docker runtime image | linux/amd64 | f1a95fc | pass (sha256:27c6d7dd01d6...) | PASS with DIST_DIR = assets copied out of the image's web-builder stage, secret grep clean | ALLOW_PUBLIC_BIND=true, COOKIE_SECURE=false, throwaway volume removed |
| Docker image / binary | linux/arm64 (GHA release matrix) | - | **OUTSTANDING** | **OUTSTANDING** | Last successful release run: https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48281675393 (f03495d3, 2026-12-09). That run predates Phase 4, so it doesn't count as proof for f1a95fc. |

Nothing was published from local builds (AGENTS rule 10). The workflows are unchanged.

## Deviations

- **Live events wait is 17s, not 5s.** `src/admin/ops.rs` sets a 15s keepalive (`ping`) and sends no initial event, so an idle gateway can't emit anything within 5s. The backend stays unchanged.
- **Bundle hashes differ.** The image's `node:22-alpine` build emits `index-RzCkHzR_.js` and `index-_Mgu2S0g.css`. The local build emits `index-BVBBQu7t.js` and `index-rrrDTOKb.css`. The vendor chunks match. Each artifact serves its own references correctly. The binary and the image just don't contain byte-identical frontend bundles. I haven't found the root cause.

## QA-05 status

**Unmet.** The arm64 row is OUTSTANDING. The release workflow requires an authorized release trigger for a revision that includes Phase 4. It publishes releases and package artifacts.

## Phase 4 resume checks

The console source at `7762463` passed the following checks on 2026-12-11. The Docker frontend stage ran a clean dependency install, typecheck, and production build. Rust formatting, Clippy, all 33 Rust tests, and benchmark compilation passed. Cargo reported the known unused `hmac` dependency warning.

| Artifact | Platform | Build | Smoke |
|---|---|---|---|
| Native gateway | linux x86_64 | PASS | PASS for its own bundle, SPA fallback, missing asset, login, session, and SSE |
| Docker runtime | linux/amd64 | PASS (`sha256:e6fd1a76c4c5`) | PASS for assets from its Docker frontend build and the same gateway checks |
| GitHub Actions release matrix | linux/arm64 | OUTSTANDING | OUTSTANDING |

Both smoke logs passed the credential scan. The latest successful release run still predates Phase 4. [GitHub Actions run](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48281675393)
