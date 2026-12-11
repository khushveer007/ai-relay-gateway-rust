# Phase 4: Whole-Console Verification and Packaging - Research

**Researched:** 2026-12-11
**Domain:** Legacy frontend cleanup, release verification, packaging smoke tests
**Confidence:** HIGH for code facts (read from the tree); MEDIUM for HeroUI toast announcement semantics (not yet confirmed)
**Requirements:** QA-01, QA-02, QA-03, QA-04, QA-05

## Summary

The cleanup is small. Only one legacy export pair is still in use, the toast: `ToastProvider` in `web/src/main.tsx:4` and `useToast` in `web/src/App.tsx:5,36`. App.tsx only calls `clear`, and nothing in the application calls `toast(...)`. Nothing outside `ui.tsx` uses `cn`. `clsx` and `tailwind-merge` are imported only by `ui.tsx`. Deleting the toast removes the last consumer of `ui.tsx`, the two dependencies, and all `.legacy-*` CSS.

Most of the phase is verification work. Playwright and axe are not installed. The Docker daemon is not reachable (`permission denied` on `/var/run/docker.sock`). arm64 evidence has to come from the existing GitHub Actions matrix.

## 04-01 Cleanup: Facts

### Legacy toast (`web/src/components/ui.tsx:10-70`)
- Keeps the newest 5 (`prev.slice(-4)` plus the new item). Each toast closes after a fixed **4200ms** `setTimeout` started when it is added, with no pause on hover or focus.
- Uses one wrapper with `role="status" aria-live="polite"`. Each item has a dismiss button labeled `Dismiss notification`.
- Placement: `fixed bottom-20 left-4 right-4 sm:bottom-4 sm:left-auto sm:right-4 sm:max-w-sm`, z-50, `gap-2`.
- `clear()` is called on auth leaving the signed-in state (App.tsx:36).

### HeroUI 3.2.9 toast (installed, `dist/components/toast/`)
- `ToastProvider` props: `placement`, `gap`, `maxVisibleToasts`, `width`, `queue`, `hotkey`, `scaleFactor`, `isExpanded`.
- The queue supports `add(content, { timeout })` with **per-toast timeout** (0 = persistent), `update`, `close`, `clear()`, `pauseAll()`, and `resumeAll()`. The default is `DEFAULT_TOAST_TIMEOUT = 4000`, so the plan must pass `timeout: 4200` explicitly or wrap `add`.
- **Behavioral difference:** React Aria timers **pause** on hover, focus, and window backgrounding. The legacy toast does not pause. D-02 says to verify parity. Decision for the planner: either accept pausing as an accessibility improvement (WCAG 2.2.1 favors it) and record that deviation, or fall back to the roughly 40-line custom provider in `console-ui.tsx`.
- **Announcement semantics are unconfirmed.** React Aria toast regions normally use `role="region"` with each toast as `role="alertdialog"`/`alert`, which may announce assertively rather than politely. Check this with Orca and the DOM before committing to native. If it is assertive, D-02 selects the custom provider.
- `maxVisibleToasts` is applied **visually**, and the queue keeps every toast. Since the app never adds toasts, this does not matter much.

### Recommendation (smallest complete change)
No current call site creates a toast, so the cheapest parity-preserving path is to move the legacy provider (about 40 lines) into `web/src/components/console-ui.tsx`. That path:
- keeps the identical timing, polite announcement, and placement
- replaces the hardcoded `red-950`/`emerald-950`/`var(--…)` classes with semantic tokens (`bg-surface`, `text-danger`, `text-success`, `border-border`)
- swaps `cn(...)` for a plain template string

Try the native HeroUI toast only if the planner wants it and Orca confirms polite announcement. Either way, keep `clear` wired to the auth transition.

### Files the change must reach
| File | Change |
|---|---|
| `web/src/main.tsx` | Swap the `ToastProvider` import |
| `web/src/App.tsx` | Swap the `useToast` import (line 5). Keep `clearNotifications` on auth exit |
| `web/src/components/ui.tsx` | Delete (306 lines) after `grep -rn "components/ui" web/src` returns zero |
| `web/src/index.css` | Delete lines 6-32, 47-57, and 67-70 (`.legacy-*` palette, color, border, bg, focus). **Keep** `.pb-safe`, which App.tsx:568 and :595 use. Keep the body font, the mono font, and the `#tester-heading` rule |
| `web/package.json` + `package-lock.json` | `npm uninstall clsx tailwind-merge` regenerates the lockfile |

Check: `grep -rnE "clsx|tailwind-merge|legacy-(view|notifications)|components/ui" web/src web/package.json` returns no matches. Then run typecheck and build.

## 04-02 Packaging: Facts

- `src/static_assets.rs`: `rust-embed` reads `web/dist/` **at compile time**. `web/` has to be built before `cargo build`, or the binary embeds stale or missing assets. `assets/*` gets `immutable` cache headers and everything else gets `no-store`. The SPA fallback serves `index.html` for paths without a dot. Mounted as `.fallback(serve_dashboard)` in `src/lib.rs:125`.
- SSE: `GET /api/admin/events` in `src/admin/ops.rs:721`. Session: `/api/admin/session`. Confirm the exact login route when writing the smoke script, for example `grep -rn '"/api/admin' src/admin`.
- Runtime config: needs `ADMIN_PASSWORD` (8 or more chars, plaintext is accepted with a warning) or `ADMIN_PASSWORD_HASH`. `GATEWAY_HOST` defaults to 127.0.0.1. A non-loopback bind requires `ALLOW_PUBLIC_BIND=true`. `COOKIE_SECURE` defaults to on for non-loopback, so **the Docker smoke on 0.0.0.0 needs `COOKIE_SECURE=false`** for an HTTP cookie login from the host, or a request to the loopback inside the container. Set `DATABASE_PATH` to a temp file for isolation.
- Dockerfile: 3 stages, `web-builder` (node:22-alpine, `npm ci || npm install`, typecheck and build) → `rust-builder` → `runtime` (debian slim, uid 10001, `/healthz` healthcheck). Note: the `|| npm install` fallback can hide lockfile drift after the dependency removal. Run a clean local `npm ci` to catch it.
- Release workflow: native matrix `x86_64`/`aarch64-unknown-linux-gnu` and Docker matrix `linux/amd64`/`linux/arm64` on native runners, then a manifest merge. Leave it unchanged (AGENTS rule 10).

### Smoke script shape (one script for binary and image)
1. `curl -s $BASE/` → extract `assets/*.js|css` from the HTML. Assert they match the `web/dist/assets` filenames, each returns 200 from the same origin, and the content-type is correct.
2. Request an unknown hash or deep path (for example `/overview`) → index.html. A missing `assets/nope.js` → 404.
3. Log in with a cookie jar, then `GET /api/admin/session` → authenticated.
4. `curl -N --max-time 5 $BASE/api/admin/events` with the cookie → check for `text/event-stream` and at least one event or keepalive.
5. Redact cookies in any output.

### Environment blockers
- **Docker:** the user can't reach the daemon. Run `sudo usermod -aG docker $USER` and re-login, or record the result as outstanding (D-10).
- **arm64:** no local proof. Use the GHA matrix run, or run QEMU `docker buildx --platform linux/arm64` (optional and slow).
- **cargo:** `which cargo` printed nothing. Confirm the Rust toolchain is on PATH before 04-02.

## 04-03 Browser Matrix: Facts

- Add `@playwright/test` and `@axe-core/playwright` as `web/` devDependencies. Neither is installed, and Playwright needs `npx playwright install chromium` (plus `--with-deps` on Linux).
- One spec for 13 surfaces × 2 themes × 3 widths = **78 screenshots**. Set the theme through `localStorage.gw_theme` before navigation, and also test the system preference with `colorScheme` emulation.
- Run `webServer` in the Playwright config against the **built binary** (not `vite dev`), using a temp `DATABASE_PATH` and `ALLOW_PRIVATE_UPSTREAMS=true` only if a mock upstream is used. Pass credentials through env and never commit them.
- axe: `new AxeBuilder({page}).withTags(['wcag2a','wcag2aa','wcag21a','wcag21aa'])`. Run it with overlays open as well (drawer, dialog) because closed overlays aren't in the DOM.
- Redaction: use `mask: [locator]` in `page.screenshot` for one-time keys, snippets, and masked hints. Turn traces off, or open them only locally and never commit them. Fill password fields via env.
- SSE checks: generate real relay traffic (for example a request through a gateway key to a local mock upstream), watch `/api/admin/events`, force a disconnect (`page.route` abort or a server restart), and assert reconnection and request-ID dedup in Logs.
- Manual checks (Orca, keyboard, reduced motion, zoom 200%/400% reflow) can't be automated. Template them into the evidence file following the `03-03-BROWSER-EVIDENCE.md` format.
- Baseline diffs (QA-04): `git diff fb4d82b -- src migrations` should be empty apart from expected items, and `git diff 3500a55 -- web/src/api* web/src/**/types*` should be empty after cleanup. Confirm the exact client and DTO paths. Note: `git log -1 fb4d82b` printed only 3500a55, so **check that `fb4d82b` exists** (`git cat-file -t fb4d82b`).

## Pitfalls
1. Building Rust before `web/` embeds a stale dashboard.
2. A Docker login fails silently because of the Secure cookie over HTTP.
3. `npm ci || npm install` in the Dockerfile hides lockfile mismatches.
4. HeroUI's 4000ms default and pause-on-hover break D-01 timing parity unless the plan handles them.
5. Removing `.pb-safe` breaks the mobile quick bar and drawer footer.
6. Screenshots and traces leaking the one-time key or session cookie.

## Open Questions for Planner
- Native HeroUI toast vs. moving the custom provider. This research recommends moving the provider, since there are zero producers and it guarantees parity.
- Docker group access before 04-02, or accept amd64 image evidence as outstanding.
- Whether `fb4d82b` resolves in this worktree.

## Validation Architecture
| Req | Automated | Manual |
|---|---|---|
| QA-01 | Playwright matrix with 78 screenshots and overflow asserts (`scrollWidth <= innerWidth`) | Review of the written observations |
| QA-02 | axe WCAG 2.1 AA per view | Orca, keyboard, reduced motion, zoom |
| QA-03 | Playwright workflows against the real gateway with a temp DB | Labeled controlled-failure cases |
| QA-04 | grep zero-consumer check and `git diff` against baselines | Visual parity with the Phase 1-3 specs |
| QA-05 | `npm ci`, typecheck, and build, then cargo fmt, clippy, test, and `bench --no-run`, then the smoke script against the binary and image | GHA arm64 run link |
