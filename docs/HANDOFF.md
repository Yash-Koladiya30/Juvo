# Handoff: where development stands

Read this first when resuming on any machine. If the owner just says "continue", follow
"How to resume" below and then the work loop in `CLAUDE.md`.

Last updated: 2026-12-18.

## Owner: start here on the next computer (Hinglish)

1. Naye computer par project lijiye: `git clone https://github.com/Yash-Koladiya30/Juvo.git`
   (pehle se hai to us folder mein `git pull`).
2. Claude Code kholiye aur likhiye: **continue**. Baaki setup Claude is file se dekh lega.
3. Yeh cheezein sirf aap kar sakte hain:
   - **ChatGPT login try karna:** `cargo run --release -p juvo-bench -- sign-in`. Browser mein
     login karke allow kijiye. Terminal mein aapke plan ke models dikhne chahiye.
   - **Mic try karna:** `pnpm tauri dev`, phir Ctrl+Space daba kar boliye. "Listening…" dikhna
     chahiye. Abhi yeh sirf awaaz sunta hai; awaaz se text banana agla kaam hai.
   - **Windows PC ho to:** Juvo wahan asli screen par kabhi nahi chala. `docs/TESTING.md` ke
     Windows wale tests chala kar result batayein.
   - **16 GB ya 32 GB RAM wala computer ho to:** `bench/README.md` ke tests chalayein, taaki us
     size ke liye sabse achha model chuna ja sake.
4. Jo GitHub par nahi hai, isliye naye computer par dobara karna hoga: AI models ka download
   (`bench/models`, 10 GB), ChatGPT login, aur API keys.

Poori kaam ki list: `docs/PLAN.md`.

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

### Working from an exFAT drive

The repo works from an external exFAT drive, but macOS leaves `._*` metadata files there and
exFAT has no symlinks. Git, ESLint and Vitest ignore those files. Two things need care:

- Build output must live on an APFS volume, or Tauri's build script trips over `._*` files.
  The second machine uses a disk image next to the repo. After a restart, mount it with
  `hdiutil attach -nobrowse ../juvo-build.sparseimage`. If the drive disconnects for a moment,
  the image is left behind in a broken state: find its `/dev/diskN` with `hdiutil info`, run
  `hdiutil detach /dev/diskN -force`, then attach it again. A local, untracked
  `.cargo/config.toml` points `build.target-dir` at `/Volumes/JuvoBuild/target`. The image
  only holds build output and can be deleted at any time.
- If a build says `capabilities/._default.json` is not valid UTF-8, run
  `find src-tauri -name '._*' -delete`.

## Rules that are easy to miss

- Commits carry **no** AI/Claude attribution lines (owner's standing rule).
- Git author for this repo: `Yash Koladiya <yash.koladiya@spaceo.in>` (set with
  `git config user.name/user.email` on each new machine).
- `.github/workflows/ci.yml` needs a GitHub token with the `workflow` scope to push. The
  second development machine has it. The workflow source is also kept in `docs/ci/ci.yml`.
- Freefall study notes are in `docs/research/freefall.md`. Don't re-read their code unless
  needed, and never copy code, prompts, UI or formats.
- Keep the dev build small (`[profile.dev]` uses line-tables debug info). If the disk fills,
  `cargo clean` is safe.

## Progress

- M0 Foundation: done except **CI** (see the latest run on GitHub).
- M1 Eyes & Hands: done except the real `AppControl` (opening apps works only in tests so far).
- M2 Brain: done except measuring the **bench suite** on T2 and T3 hardware.
- M3 Voice: push-to-talk done; speech-to-text, wake word and TTS not started.
- M4, M5: not started. M6: connections to other models done in `providers/`, rest not started.
- 31 unchecked tasks remain in `docs/PLAN.md` (including CI and the bench suite).

## Next step

**M3 Voice, speech-to-text.** `ears::PushToTalk` hands over an `Utterance` (16 kHz mono) on
release; `src-tauri/src/listening.rs` currently only reports its length. Add a Whisper-class
model behind a trait, with speech models in `crates/juvo-core/models.json` (role
`speech_to_text`) measured in `bench/` like the planner models. Watch out: whisper.cpp and
llama.cpp each bring their own copy of ggml, which can clash when linked into one program.

When planner, prompt or loop code changes, run `juvo-bench run qwen3.5-4b-q4` before and after
(see `bench/README.md`). Known weak spot: scrolling a list to find something.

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
| `ears/`                                         | push-to-talk: tap or hold, resampling, level; speech-to-text comes next                                                                                                                                                                                                                                                |
| `providers/`                                    | the user's other models: local servers and cloud services, discovery, destination                                                                                                                                                                                                                                      |
| `models/`                                       | manifest + verified resumable downloader                                                                                                                                                                                                                                                                               |
| `hardware.rs`, `settings/`, `audit/`, `mode.rs` | tiers, config + keychain helpers, audit log, modes                                                                                                                                                                                                                                                                     |
| `e2e_tests.rs`                                  | pipeline tests against the fixture                                                                                                                                                                                                                                                                                     |

Other crates:

- `crates/juvo-llm`: llama.cpp `LocalModel`, chat templates, kept instruction prefixes.
- `bench`: `juvo-bench`, the task suite, results and per-tier model choice.
- `src-tauri`: the app shell; `--fixture` opens the test page.
- TypeScript UI in `src/`; `fixture.html` is the test page.

## Things not yet verified at runtime

- The Windows OS code (capture, accessibility, input, hotkey, microphone): the unit tests run
  on Windows in CI, but these parts need a real Windows machine. Smoke commands are in
  `docs/TESTING.md`.
- The real microphone, and push-to-talk in the running app (docs/TESTING.md).
- Every provider in `providers/` against the real service, ChatGPT sign-in included
  (`juvo-bench sign-in`, then `juvo-bench run chatgpt/<model>`).
- macOS real capture and accessibility smoke tests need Screen Recording and Accessibility
  permission for the terminal/IDE.

## Open questions for the owner

See "Questions for owner" in `docs/PLAN.md`:

- running the bench suite on 16 GB and 32 GB machines
- raising the macOS minimum to 14
- the permission grants for the smoke tests
