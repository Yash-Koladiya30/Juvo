# Handoff: where development stands

Read this first when resuming on any machine. If the owner just says "continue", follow
"How to resume" below and then the work loop in `CLAUDE.md`.

Last updated: 2026-12-17.

## How to resume

1. Set up the machine (once per machine):
   - Rust stable (`rustup`, components `rustfmt`, `clippy`), Node 24 and pnpm 10.
   - cmake (needed to build llama.cpp): `brew install cmake` on macOS; on Windows, Visual
     Studio Build Tools (C++) plus cmake.
   - `pnpm install`.
   - Optional, for Windows cross-checks from a Mac: `rustup target add x86_64-pc-windows-msvc`.
2. Check everything is green before changing anything:
   ```sh
   cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   pnpm lint && pnpm typecheck && pnpm test
   ```
3. Continue the **next step** below, then take the first unchecked task in `docs/PLAN.md`.

## Rules that are easy to miss

- Commits carry **no** AI/Claude attribution lines (owner's standing rule).
- Git author for this repo: `Yash Koladiya <yash.koladiya@spaceo.in>` (set with
  `git config user.name/user.email` on each new machine).
- `.github/workflows/ci.yml` is committed **locally only**. The GitHub token on the first
  machine lacked the `workflow` scope, so pushes are done as
  `git push origin HEAD~1:main` with the CI commit kept as the last local commit. If your
  token has the `workflow` scope, just `git push origin main` and the CI commit goes up too.
  On a fresh clone the CI file is not present: copy `docs/ci/ci.yml` to
  `.github/workflows/ci.yml`, commit it as the last commit, and keep pushing with
  `git push origin HEAD~1:main` until the token has the `workflow` scope.
- Freefall study notes are in `docs/research/freefall.md`. Don't re-read their code unless
  needed, and never copy code, prompts, UI or formats.
- Keep the dev build small (`[profile.dev]` uses line-tables debug info). If the disk fills,
  `cargo clean` is safe.

## Progress

- M0 Foundation: done except **CI** (blocked on the token's `workflow` scope).
- M1 Eyes & Hands: done.
- M2 Brain: done except the two tasks below.
- M3–M6: not started.
- 31 unchecked tasks remain in `docs/PLAN.md` (including CI).

## Next step (was in progress)

**Per-action latency clocks.** `crates/juvo-core/src/brain/clock.rs` exists and is tested
(ActionTiming, summaries, TimingLog). Still to do: in `brain/session.rs` `run_turn`, measure
observe (snapshot at turn start), line (plan start → action line complete), guard, execute
and effect (settle) times per action. Emit `SessionEvent::Timing(ActionTiming)` and assert it
in the session tests. Then tick the task.

After that: the **bench suite** (`bench/`). It needs real models downloaded (GGUF plus
`mmproj` for vision) and several GB of disk. Pick per-tier defaults by measured success rate
and first-action latency, and write them into the model manifest.

## Architecture map (Rust: `crates/juvo-core/src`)

| Module                                          | What it is                                                                                                                                                                                                                                                                                                             |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `platform/`                                     | OS traits + `fake` (FakePlatform, `fake::fixture`), `macos/` (ScreenCaptureKit capture, AX tree, CGEvent input, event-tap monitor, system control), `windows/` (WGC capture, UIA tree, SendInput + window-message input, LL hooks, system control), `keychain`, pure rule tables (`tree_rules`, `uia_map`, `win_keys`) |
| `eyes/`                                         | change detection + heartbeat, numbered `ElementList`, secure-field masking, frame → model image                                                                                                                                                                                                                        |
| `action.rs`                                     | strict JSON-lines action format + `LineBuffer`                                                                                                                                                                                                                                                                         |
| `guard/`                                        | policy + `rules` (deny/confirm tables, "never laxer" tests); `Approval` only constructible here                                                                                                                                                                                                                        |
| `hands/`                                        | executes approvals: accessibility → targeted input → raw input; Focus Halo; stale-target check                                                                                                                                                                                                                         |
| `stop.rs`                                       | `StopToken`, `StopSwitch` (Esc twice / pause), spoken stop phrases                                                                                                                                                                                                                                                     |
| `brain/`                                        | `model` trait, `planner` + `grammar`, `session` (streaming turn), `task` (verify/re-plan loop), `instant` intents, `decide` checks, `clock`                                                                                                                                                                            |
| `models/`                                       | manifest + verified resumable downloader                                                                                                                                                                                                                                                                               |
| `hardware.rs`, `settings/`, `audit/`, `mode.rs` | tiers, config + keychain helpers, audit log, modes                                                                                                                                                                                                                                                                     |
| `e2e_tests.rs`                                  | pipeline tests against the fixture                                                                                                                                                                                                                                                                                     |

Other crates:

- `crates/juvo-llm`: llama.cpp `LocalModel`.
- `src-tauri`: the app shell; `--fixture` opens the test page.
- TypeScript UI in `src/`; `fixture.html` is the test page.

## Things not yet verified at runtime

- Every Windows code path: it compiles (clippy cross-check) but has never run. Needs a
  Windows machine or CI. Smoke commands are in `docs/TESTING.md`.
- macOS real capture and accessibility smoke tests need Screen Recording and Accessibility
  permission for the terminal/IDE.

## Open questions for the owner

See "Questions for owner" in `docs/PLAN.md`:

- the CI token scope
- raising the macOS minimum to 14
- the permission grants for the smoke tests
