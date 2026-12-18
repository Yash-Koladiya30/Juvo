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
  `cargo clean` is safe. On the first Mac the disk is small: `target/debug` reached 12 GB in
  one day and, together with model downloads, filled the disk, which made unrelated tests
  fail. Check `df -h /` before downloading models, and delete models that lost a benchmark
  (their results stay in `bench/results`).

## Progress

- M0 Foundation: done. CI is green on macOS and Windows.
- M1 Eyes & Hands: done. Real app opening (`OsApps`) is new and has only been smoke-tested read-only on macOS.
- M2 Brain: done except measuring the **bench suite** on T3 hardware (T1 and T2 defaults: `qwen3.5-4b-q4`).
- M3 Voice: push-to-talk, speech-to-text (T2 default: Whisper small) and the wake word are done; TTS not started.
- M4, M5: not started. M6: connections to other models done in `providers/`, rest not started.
- 27 unchecked tasks remain in `docs/PLAN.md` (including the bench suite).

## Next step

**Windows CI first, then the app's conductor (M4), then optional TTS.**

1. Windows CI has failed in the "Rust tests" step since `1d88101` (archive unpacking in
   `models/download.rs`); macOS passes. Read the log (`gh run view --log-failed` on a machine
   with the GitHub CLI) and fix it. Two guesses were already applied without effect or proof:
   closing the archive before deleting it, and closing each unpacked file before renaming it.
2. Optional local TTS (M3's last task): sherpa-onnx, already linked by `juvo-speech`, has
   text-to-speech; pick a voice model for English and Hindi the same measured way.
3. M4: the Juvo Bar's UI (`src/bar.ts`) and the conductor behind it exist and are joined in
   the app (`src-tauri/src/brain.rs`; see the PLAN log), but only tested on the fake platform.
   Next: try it for real (below), then the overlay window for the Focus Halo (replace
   `NoOverlay`), then the bar as a frosted, always-on-top strip at the top of the screen.
   The palette changed to sky / night / white and the logo is being chosen (PLAN, Questions).

Try by hand when you can (nothing below has been tried with a real voice yet):

```sh
cargo run --release -p juvo-bench -- download whisper-small-int8
cargo run --release -p juvo-bench -- download kws-zipformer-gigaspeech-3.3m
JUVO_MODELS_DIR="$PWD/bench/models" pnpm tauri dev
```

Also download the planner (`download qwen3.5-4b-q4`, 2.7 GB). Hold Ctrl+Space and speak, or
type a request; after the microphone is allowed and the app restarted, say "Hey Juvo, open
the calculator". Start with Preview mode (the menu in the bar): it plans and changes nothing.
Acting on other apps needs Accessibility permission, and Esc-twice needs Input Monitoring.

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
| `wake/`                                         | "Hey Juvo": wake session (timed in samples), listener, wake-phrase stripping                                                                                                                                                                                                                                           |
| `stop.rs`                                       | `StopToken`, `StopSwitch` (Esc twice / pause), spoken stop phrases                                                                                                                                                                                                                                                     |
| `brain/`                                        | `model` trait, `planner` + `grammar`, `session` (streaming turn), `task` (verify/re-plan loop), `instant` intents, `decide` checks, `clock`                                                                                                                                                                            |
| `ears/`                                         | push-to-talk: tap or hold, resampling, level; speech-to-text interface and dictation worker                                                                                                                                                                                                                            |
| `providers/`                                    | the user's other models: local servers and cloud services, discovery, destination                                                                                                                                                                                                                                      |
| `models/`                                       | manifest + verified resumable downloader                                                                                                                                                                                                                                                                               |
| `hardware.rs`, `settings/`, `audit/`, `mode.rs` | tiers, config + keychain helpers, audit log, modes                                                                                                                                                                                                                                                                     |
| `e2e_tests.rs`                                  | pipeline tests against the fixture                                                                                                                                                                                                                                                                                     |

Other crates:

- `crates/juvo-llm`: llama.cpp `LocalModel`, chat templates, kept instruction prefixes.
- `crates/juvo-speech`: sherpa-onnx `LocalStt` (Whisper + Silero voice detector) and `LocalWake`.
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
