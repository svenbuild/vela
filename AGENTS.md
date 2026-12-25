# AGENTS.md

Rules for coding agents working on Vela.

## Project

Vela is a file manager for Linux and Windows. It takes part of its layout from
the Windows 11 Explorer and uses the look of the Glyph rice (black, white dots,
one red). Built with Tauri v2, Vue 3 and Rust, licensed GPL-3.0-or-later.

- Product decisions: `docs/DECISIONS.md`. Do not change them without a reason
  written down there.
- Status per feature: `docs/ROADMAP.md`. Update it in the same PR as the feature.

## Build and test

- Dev shell (NixOS): `scripts/dev-shell.sh <command>`, for example `scripts/dev-shell.sh cargo test`.
  Same environment as `nix-shell --run`, but it starts in about 0.2 instead of 5 to 10 seconds.
  Other distros: Tauri v2 prerequisites.
- Frontend tests: `npm run test:unit:run`. Types: `npm run ts`. Lint: `npm run lint:check`.
- Rust tests: `cd src-tauri && cargo test`.
- Debug build: `npx tauri build --debug --no-bundle`, binary in `src-tauri/target/debug/`.
- New worktree on the owner's PC: run `vela-seed-target` before the first Rust build.
  It copies a ready build of main into `src-tauri/target` (a cold build takes about 10 minutes).
- While iterating, run only the affected tests (`npx vitest run <file>`, `cargo test <name>`).
  Run the full suites once before pushing. `npm run ts` is incremental and fast on reruns.
- Wait for a condition (file, port, log line, window) with a short poll loop and a timeout,
  not with fixed `sleep` calls.
- Never set `WEBKIT_DISABLE_DMABUF_RENDERER=1`. With WebKitGTK 2.54 on
  NVIDIA it leaves the window mostly white.

## Rules

- Simple solutions, no duplicate code. Reuse existing helpers.
- Keep the GPL-3 headers, LICENSE.md and the folded legal notices in
  Settings > App updates. No other mention of the original project.
- Every new or changed visible feature is checked in the running app with a screenshot, not only by tests.
  Not needed when only a text or label changes: there the tests that use the old text are enough.
- New UI text goes into `src/localization/messages/en.json` and all other locales
  (run `npm run sync-i18n`).
- Commits, branches, PRs and releases never mention AI tools or assistants, and
  have no co-author lines for them.
- Work on a branch and open a PR to `main`; CI must be green before merge.
