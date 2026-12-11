# 04-02 Packaging Evidence (QA-05)

Recorded 2026-12-11. The initial gates below were run at revision `f1a95fc`.

## Current packaging status

Native x86_64 and Docker amd64 build and smoke evidence passed. The Actions-built arm64 package and image passed their build checks, and the pinned arm64 runtime image passed the console smoke and credential scan. [Native and amd64 rerun](#phase-4-resume-checks) · [Arm64 build](#arm64-release-packaging) · [Arm64 smoke](#arm64-runtime-smoke)

## Initial gates

| Gate | Result |
|---|---|
| web: rm -rf node_modules && npm ci, typecheck, build | pass |
| cargo fmt --all -- --check | pass |
| cargo clippy --all-targets -- -D warnings | pass (only the known `hmac` unused-dependency manifest warning, present at fb4d82b, doesn't fail the build) |
| cargo test | pass (24 + 9) |
| cargo bench --no-run | pass |
| cargo build --release | pass (13,378,864 bytes) |
| git diff fb4d82b -- Cargo.toml | empty |

## Initial artifacts

| Artifact | Platform | Revision | Build | Smoke | Notes |
|---|---|---|---|---|---|
| Native binary | linux x86_64 | f1a95fc | pass | PASS (scripts/smoke-console.sh), secret grep clean | temp DATABASE_PATH, fresh secrets |
| Docker runtime image | linux/amd64 | f1a95fc | pass (sha256:27c6d7dd01d6...) | PASS with DIST_DIR = assets copied out of the image's web-builder stage, secret grep clean | ALLOW_PUBLIC_BIND=true, COOKIE_SECURE=false, throwaway volume removed |
| Docker image / binary | linux/arm64 (GHA release matrix) | - | **OUTSTANDING** | **OUTSTANDING** | Last successful release run: https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48281675393 (f03495d3, 2026-12-09). That run predates Phase 4, so it doesn't count as proof for f1a95fc. |

Nothing was published from local builds (AGENTS rule 10). The workflows are unchanged.

## Deviations

- **Live events wait is 17s, not 5s.** `src/admin/ops.rs` sets a 15s keepalive (`ping`) and sends no initial event, so an idle gateway can't emit anything within 5s. The backend stays unchanged.
- **Bundle hashes differ.** The image's `node:22-alpine` build emits `index-RzCkHzR_.js` and `index-_Mgu2S0g.css`. The local build emits `index-BVBBQu7t.js` and `index-rrrDTOKb.css`. The vendor chunks match. Each artifact serves its own references correctly. The binary and the image just don't contain byte-identical frontend bundles. I haven't found the root cause.

## Initial QA-05 status

The arm64 build and smoke were outstanding at the initial checkpoint. The latest successful release available then predated Phase 4.

## Phase 4 resume checks

The console source at `7762463` passed the following checks on 2026-12-11. The Docker frontend stage ran a clean dependency install, typecheck, and production build. Rust formatting, Clippy, all 33 Rust tests, and benchmark compilation passed. Cargo reported the known unused `hmac` dependency warning.

| Artifact | Platform | Build | Smoke |
|---|---|---|---|
| Native gateway | linux x86_64 | PASS | PASS for its own bundle, SPA fallback, missing asset, login, session, and SSE |
| Docker runtime | linux/amd64 | PASS (`sha256:e6fd1a76c4c5`) | PASS for assets from its Docker frontend build and the same gateway checks |
| GitHub Actions release matrix | linux/arm64 | OUTSTANDING | OUTSTANDING |

Both smoke logs passed the credential scan. The latest successful release run still predates Phase 4. [GitHub Actions run](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48281675393)

## Arm64 release packaging

GitHub Actions canceled Release run `48818836967` overall. Prepare Release resolved `v1.0.1` at `cbebe20a48638f1e90ddf109006feeaeed90306f`. Both arm64 jobs checked out that SHA and succeeded. The multi-architecture manifest and GitHub Release publication jobs were canceled. [Release run](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967) · [Prepare Release](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/job/150101822077)

- Build Linux (arm64) compiled `aarch64-unknown-linux-gnu`, packaged the tarball and checksum, and uploaded both as `binary-arm64`. `sha256sum --check` passed for `ai-relay-gateway-linux-arm64.tar.gz` with SHA-256 `487388281f5f58a3c6c5b6d836e4f87aabe8f2ff4a6a6dca633178a2cdb89262`. `readelf -h` reported `ELF64` and `AArch64`. [Job](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/job/150102240028) · [binary-arm64](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/artifacts/16538249368)
- Build Docker (arm64) built and pushed the platform image by digest, exported the digest, and uploaded `digests-arm64`. Its retained OCI index is `ghcr.io/khushveer007/ai-relay-gateway-rust@sha256:f3ef9a656178bbb91d1036d60142329eec522f73fc7af399686bdf26d986a814`. The downloaded digest, job log, raw index SHA-256 and Docker pull digest agreed. The index points to linux/arm64 image manifest `sha256:7e9f9c3b5a5d44f5c841ce7e91ff8802e3809eeddaa777787c89fdff96f911c8`. Docker reported `linux/arm64` and `org.opencontainers.image.revision=cbebe20a48638f1e90ddf109006feeaeed90306f`. [Job](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/job/150101879455) · [digests-arm64](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/artifacts/16540771289)
- Build Embedded Dashboard passed `npm ci`, typecheck and production build. The retained `web-dist` download supplies the frontend bundle for the standalone binary job. [Job](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/job/150101879427) · [web-dist](https://github.com/khushveer007/ai-relay-gateway-rust/actions/runs/48818836967/artifacts/16538129493)

`git diff 333ed95541ebed7f65e5fcb6d0f5a578ccbbfe7f cbebe20a48638f1e90ddf109006feeaeed90306f -- .github/workflows/release.yml .dockerignore Dockerfile Cargo.toml Cargo.lock benches src migrations web` showed only the `1.0.0` to `1.0.1` package version changes in `Cargo.toml`, `Cargo.lock`, `web/package.json` and `web/package-lock.json`. The Phase 04 console and runtime build inputs match the verified revision.

## Arm64 runtime smoke

On 2026-12-11, Docker pulled and started `ghcr.io/khushveer007/ai-relay-gateway-rust@sha256:f3ef9a656178bbb91d1036d60142329eec522f73fc7af399686bdf26d986a814` with `--platform linux/arm64`. The x86_64 host used QEMU user-mode 10.2.1 from Ubuntu's `qemu-user` package. The test mounted only the static interpreter read-only and used it to invoke the image's `/usr/local/bin/ai-relay-gateway serve` entrypoint. The harness used a direct `/healthz` probe in place of the image's Docker health command because the container had no system-wide arm64 interpreter registration.

The gateway used a disposable SQLite volume, environment-only test credentials, `COOKIE_SECURE=false` and an ephemeral port bound to `127.0.0.1`. `/healthz` returned HTTP 200. The harness populated `DIST_DIR` with the safe JavaScript and CSS paths referenced by the image's own served index. `scripts/smoke-console.sh` separately fetched those paths and verified their HTTP status and content types. The retained Actions `web-dist` belongs to the standalone binary build.

The smoke command exited `0` with pipefail enabled. Exact-value scans of the smoke and gateway logs passed for the fixture password, encryption key, session cookie and both login and session CSRF values. The container, SQLite volume and local fixture files were removed.

```text
ok asset /assets/charts-DtM3eeC5.js
ok asset /assets/icons-_T9NRT9Q.js
ok asset /assets/index-Byg-HrXY.css
ok asset /assets/index-DiU9HDyz.js
ok spa fallback
ok missing asset 404
ok login
ok session
ok sse
PASS
```
