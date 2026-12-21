# Handoff: where development stands

Read this first when resuming on any machine. If the owner just says "continue", follow
"How to resume" below and then the work loop in `CLAUDE.md`.

Last updated: 2026-12-21.

## Owner: start here on the next computer (Hinglish)

1. Naye computer par project lijiye: `git clone https://github.com/Yash-Koladiya30/Juvo.git`
   (pehle se hai to us folder mein `git pull`).
2. Claude Code kholiye aur likhiye: **continue**. Baaki setup Claude is file se dekh lega.
3. Abhi kya try karna hai, woh neeche "Next step" mein sabse upar hai.
4. Yeh cheezein sirf aap kar sakte hain:
   - **App chalana aur try karna.** Mac par Claude se kahiye "Juvo chala do", ya khud
     `pnpm tauri dev`. Naye Mac par permissions (Microphone, Accessibility, Input Monitoring,
     Screen Recording) dobara deni hongi: Setup → Permissions → Allow, phir "Restart Juvo".
   - **"Juvo Development" certificate ka backup:** Keychain Access → My Certificates →
     "Juvo Development" → Export. Password wali `.p12` file kisi safe jagah rakhiye (repo
     mein kabhi nahi). Iske bina yeh Mac kharab hua to testers ko har permission dobara
     deni padegi. Doosra Mac release banaye to wahan yahi file import kijiye.
   - **Sign in try karna:** Setup mein "Continue with ChatGPT" ya "Sign in with OpenRouter".
   - **Windows PC ho to:** Juvo wahan asli screen par kabhi nahi chala. `docs/TESTING.md` ke
     Windows wale tests chala kar result batayein.
   - **32 GB RAM wala computer ho to:** `bench/README.md` ke tests chalayein (T3).
5. Jo GitHub par nahi hai, isliye naye computer par dobara karna hoga: AI models ka download
   (app ke Setup se, ya `juvo-bench download ...`), sign in, API keys, aur Juvo ki apni
   settings, notes aur Skills (yeh sirf usi computer par rehte hain).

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
- That same local `.cargo/config.toml` also names `tools/dev-sign/run.sh` as the runner, by full
  path. Neither it nor the build image is in Git. On a new Mac set the signing up as
  `docs/TESTING.md` says; without it everything still builds, but macOS asks for permissions
  and the keychain again after each rebuild. If this drive is plugged into a computer that has
  no `JuvoBuild` image mounted, mount it or remove the `target-dir` line; on Windows delete
  the file.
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

- CI green on macOS and Windows at `79b9e63` (2026-12-20).
- M0 Foundation, M1 Eyes & Hands: done.
- M2 Brain: done except the bench suite on T3 hardware.
- M3 Voice: push-to-talk (Ctrl+Space, Fn, Right Option twice), speech-to-text (Juvo's model,
  the Mac's own recogniser, an OpenAI key or OpenRouter), wake word, Live mode and spoken
  replies are built. Left: early transcription, and hearing the spoken replies once.
- M4 UI: built and used on a real Mac since 2026-12-19. Tasks stay unticked until the owner has
  walked through them.
- M5 Skills: saving, matching, replay and the Skills tab are built; parameters and offering to
  update a skill are not.
- M6 Ship: providers and sign-ins, and test builds signed with the "Juvo Development"
  certificate, and a Windows installer built by GitHub Actions (not signed). No notarization, no
  auto-update.
- Windows: only compiled and tested by CI, never run on a real screen.
- README (2026-12-21): a guide for users with pictures of the screens. GitHub's About has a
  description and topics.

## What happened on 2026-12-18 (one long session on the 16 GB M1)

In order. Every item is in the PLAN log with more detail.

1. **Real app opening** (`OsApps`), **speech-to-text** (`juvo-speech`, Whisper through
   sherpa-onnx), **wake word** ("Hey Juvo"), T2 benchmark (planner default `qwen3.5-4b-q4`,
   speech default `whisper-small-int8`).
2. **Conductor** (`brain::conductor`): the app now acts on requests. Overlay window (Focus Halo,
   Teach marks, Progress Ribbon), Teach mode, confirm card by voice / keys / buttons, activity
   viewer, settings screen.
3. **Windows CI** was red for a long time. Cause: `rust-cache` dropped the speech library's
   DLLs. Fixed in `crates/juvo-speech/build.rs` (copies them back on every build).
4. **Brand.** The owner rejected the first palette and logo as "AI looking". Now: sky, night
   and white (SPEC §8.1), Sora + IBM Plex fonts (bundled), and the mascot: character A, the
   glossy sky-blue sprite. App icon is the character alone on a transparent PNG.
5. **Setup screen** for a friend: model download with progress, live permission checks, and a
   test build (`pnpm tauri build --bundles app`, ad-hoc signed, 20 MB `.dmg` made with
   `hdiutil`).
6. **Product decision: the user chooses who does the thinking**, at first run, with no hidden
   default. "Start fast" = their own account; "Keep it private" = Juvo's 2.7 GB planner.
   Reasons: a 3 GB download loses people, cloud-only would be a copy of Freefall, and Juvo has
   no server costs either way. SPEC §1, §5.8, §8.4.
7. **Accounts** (`src-tauri/src/accounts.rs`, `src/accounts.ts`): "Continue with ChatGPT",
   "Sign in with OpenRouter", API keys for Claude / OpenAI / Gemini / DeepSeek, and AI programs
   found running on the computer (Ollama, LM Studio…). Claude and Gemini plans cannot be used
   by other apps, and Juvo never reads another app's sign-in.
8. **README** with pictures whose words are drawn from the brand fonts
   (`node tools/readme/build.mjs`). The owner did not want the mascot turnaround in it.
9. **Juvo Bar as its own frosted window** at the top of the screen, **menu-bar icon**, and
   **"Try it"** in Setup (a safe first request in Preview, the modes).
10. **The Spark** (`src/spark.ts`): Juvo's own pointer, designed from scratch after the owner
    showed Freefall's animated cursor. It is the dot of the mascot's curl; it never follows the
    user's mouse.
11. **Sky-and-beach scene** (`src/sky.ts`) at the top of the main window, following the clock.
12. **Hearing through an account** (`providers::transcribe`): OpenAI key or OpenRouter. The
    ChatGPT plan and Claude cannot take sound (checked in their documentation that day).
13. The owner asked to add what Freefall has and Juvo lacks. Built, one commit each: the "what
    is sent, and to whom" block with the one-app Private Window picker (`cf5555e`), spoken
    replies in the system's voice (`5bd56f2`), "remember that …" notes (`7807260`), an update
    check (`3454bbc`), remembering the last 15 requests (`7873621`), Live mode without the
    wake word (`fb99e62`).
14. **First real start of the built app**, by Claude from the command line: it runs, idles at
    100 MB and 0 % CPU, and has its three windows. One bug found and fixed (`3f841f7`).
15. **Skills** (`a337196`, `bd0e59e`, `2564f8e`): a clean multi-step task is offered as "Save as
    Skill" in the bar; asking the same way replays it through the guard without the planner;
    a Skills tab to rename, edit phrases, run, export, delete, and to add a pasted skill after
    seeing every step.
16. **Light app, full-window scene** (`1669a7f`): the owner wants no dark mode and the living
    sea, sky and clouds as the background of the whole app. Content sits on white glass.

Owner's standing wishes from this session:

- Think and act like the product owner; do not ask about every small thing.
- One commit per fix, pushed.
- No AI attribution in commits. Do not copy Freefall (see CLAUDE.md); study it only.
- The look: sky, beach, natural gentle movement. No "AI looking" colours.
- Do not show internal design material (such as the mascot from behind) to users.
- Replies to the owner: short. They write in Hinglish.
- The app is light only, never dark. The whole background is a beach at sunset: a blue sky,
  with pink, orange and gold only along the horizon where the sun sets (the owner rejected a
  sky that was purple all over), coconut palms, a lounger under an umbrella, a sailboat and a
  paddle-boarder. It should look as real as it can ("original dikhna chahiye"). It is CSS and
  SVG drawings (`public/scene/`), so it is stylised.
- The background does not move: the owner asked for no animation, to keep CPU low.
- No timers on confirmations; what the user said runs at once (SPEC §6.2, 2026-12-19).
- Panels are clear frosted glass: the sunset must show through. The owner rejected milky,
  mostly white glass ("white hi dikh raha hai").
- To see the UI as WebKit draws it without Screen Recording permission, render a page in a
  window of your own and capture only that window (`CGWindowListCreateImage` with
  `.optionIncludingWindow`, built for macOS 14). `WKWebView.takeSnapshot` leaves backdrop blur
  out, so it cannot show glass.
- Fonts (owner's pick, 2026-12-19): Great Vibes only for the name "Juvo", Josefin Sans for
  headings, Jost for all other text, IBM Plex Mono for plans and logs (SPEC §8.1), in the app
  and in the README pictures (`node tools/readme/build.mjs`).
- The README is for users (2026-12-21): how to install, set up and use Juvo, with pictures.
  No developer caveats there ("not tried on Windows", status tables); those stay in this file
  and in the PLAN. Pictures of Juvo at work must show a Mac desktop with a real app or website
  behind the bar, never Juvo's own test page.
- "Do not think about privacy here, build it": the owner overrode my privacy objections for
  recent requests and Live mode. Still say plainly on screen what is kept and what is sent.
- "Build everything that is missing, and test it yourself before I test": Claude should start
  the built app after changes (`target/release/bundle/macos/Juvo.app/Contents/MacOS/juvo-app`,
  then check it stays up and list its windows) and stop it again.

Things that went wrong and are worth knowing:

- **The disk filled twice** and then no command could even start (the tool needs a little
  space to capture output). `target/` grows to 9 GB and more. Check `df -h /` before builds
  and model downloads; `rm -rf target/debug` is always safe.
- The model files in `bench/models` were partly removed during a clean-up; download again
  when needed.
- This Mac's GitHub token has no `workflow` scope, and `gh` is not installed. CI results were
  read in the owner's Chrome.

## Next step

**Built 2026-12-19/20, not yet tried by the owner with real keys, voice or apps** (see the PLAN
log for those days). Ask the owner to try, then fix what shows up:

1. Hold Fn and speak; press Right Option twice and speak (needs Input Monitoring for
   `juvo-app`). The first spoken request with the Mac's own recogniser asks for Speech
   Recognition.
2. Setup → Permissions: "Allow Screen Recording" puts Juvo in the system list; "Restart Juvo"
   after allowing it.
3. "close Chrome", "quit Calculator", "Chrome बंद करो" close the app; "close window" goes to
   the planner.
4. The Live switch in the menu-bar panel: stays on after a restart.
5. The Spark resting beside the mouse pointer and following it; Settings → Display switches it
   off. Check how it feels while the mouse moves, and CPU in a release build
   (`tools/release/build-mac.sh`): the development build spends about 8 % on the always-open
   microphone (unoptimised resampling), the pointer thread about 1 %.

**Where the hand test stopped (2026-12-19, night).** Claude tested the running app from this
IDE (it has Screen Recording and Accessibility now) and fixed what it found; see the PLAN log
for 2026-12-19. Start it with `JUVO_SHOW_IN_CAPTURE=1 pnpm tauri dev` so the bar and the
Spark show in screenshots. Before typing anything, check that Juvo is in front and its own
field has the keyboard: once a keystroke went to a macOS password dialog instead. Left to do:

1. "close tab" with Calculator in front: no card now, and only Calculator's window closes.
2. Esc twice to stop a running task; holding Ctrl+Space and speaking (needs the owner's
   voice); the ChatGPT sign-in again (the owner clicks Allow; read the `Juvo, ChatGPT
sign-in:` lines in the dev output).
3. Built (2026-12-19), not yet clicked for real: a click on the menu-bar icon opens Juvo's
   own panel (`src-tauri/src/panel.rs`, `src/panel.ts`), and after Setup Juvo starts with
   no window and no Dock icon. Check: the panel opens right under the icon and goes when
   clicking elsewhere, a second click on the icon closes it, typing a request works, "Done"
   on the last Setup step hides the window and opens the panel with its welcome line.
   3a. "ChatGPT through Codex" (`providers::codex`) has only met a stand-in: install Codex
   (`brew install codex` or `npm i -g @openai/codex`), sign in from Setup, use a model, and
   check that the plan streams and that Codex never runs anything.
4. Done (2026-12-19): development builds are signed with a free, self-signed "Juvo
   Development" certificate on this Mac, so the keychain's "Always Allow" lasts across
   rebuilds. On another Mac, set it up once as `docs/TESTING.md` says (`tools/dev-sign/`).
   Test builds for other people come from `tools/release/build-mac.sh`, signed with the same
   certificate, so testers keep their permissions when they update. Every release must be
   signed with this one certificate; the owner still has to back up its key.

**Test the running app by hand, with computer use (2026-12-19).** The owner asked Claude to take
control of the Mac and test the whole app. Either a session inside the Claude desktop app
(Computer use on in its settings), or an IDE session once the owner has given the IDE
(Antigravity) Screen Recording and Accessibility in System Settings → Privacy & Security and
restarted it: then `screencapture -x` shows the screen, and `osascript` (System Events) can
press buttons and type. Check first with `screencapture -x` that the permission took. Then:

1. Mount the build image if needed, then `pnpm tauri dev` (see "Working from an exFAT drive").
2. Walk every screen: Setup (the choice, accounts, "What is sent", Try it), Skills, Activity,
   Settings; the bar (Ctrl+Space tap and hold, "Ask Juvo…" in the menu bar); the Spark and Focus
   Halo while a request runs ("open the calculator" needs no model); Stop (Esc twice).
3. ChatGPT sign-in: the owner clicks "Allow" on OpenAI's page themselves. Its first real try
   ended "Juvo was not connected"; each failing step now prints one line starting
   `Juvo, ChatGPT sign-in:` in the `pnpm tauri dev` output. Read it and fix that step.
4. Juvo lives in the menu bar after Setup: built 2026-12-19 (see item 3 above).

Never type the owner's passwords or approve account access for them.

**README screenshots (2026-12-21).** `tools/shots/build.sh` takes them all; one again with
`tools/shots/build.sh <name>`. They are the app's real pages with made-up data, not captures
of Juvo running: this Mac's IDE has no Screen Recording permission. The six desktop pictures
use a browser window of the tool's own on Wikipedia, and scripted steps. To replace them with
real captures: give the IDE Screen Recording, install a planner (or connect an account), run
`JUVO_SHOW_IN_CAPTURE=1 pnpm tauri dev`, ask Juvo for the same task over Chrome, and save the
captures over `assets/readme/shots/{listening,working,confirm,done,teach,panel}.jpg`. When a
screen's look or wording changes, take its picture again. After `git pull`, run
`pnpm install` first (the fonts changed on 2026-12-19).

**Downloads on GitHub (2026-12-21).** The README's buttons (under the title and in Download,
drawn by `tools/readme/build.mjs`) link to the `.dmg` and the Windows `.exe` of the newest release. How to publish the next one: `docs/TESTING.md`,
"Publishing a release". Mac builds must come from the Mac with the "Juvo Development"
certificate (the second machine, on the exFAT drive; the first Mac does not have it): a release
signed any other way makes every later version a different app to macOS. The `.dmg` is for Apple
silicon only. The `.exe` was installed and started on GitHub's build machine, not yet on a real
PC.

### Before that

**First: run the app for real** (owner, see the top of this file) and fix what shows up. All
four items below are built (2026-12-18) but, like everything else, not yet run. They came from
the owner's request ("do all of it", 2026-12-18), the things Freefall has and Juvo lacks,
one commit each. Tick them off here as they land:

1. [x] A clear "what is sent, and to whom" block in Setup, with the one-app Private Window
       picker right there (`privacy.private_window_app` exists in the settings and the guard).
2. [x] Spoken replies (PLAN M3 TTS): the system's own voice first, so nothing is downloaded.
3. [x] "Remember …" preferences (PLAN M5): local, viewable, deletable.
4. [x] A daily update check (PLAN M6), off unless the user turns it on.

5. [x] Remembering recent requests by itself, and a Live mode (hands-free, no wake word). The
       owner asked for both after I had left them out for privacy reasons ("do not think about
       privacy here, build it"). Pointer tolerance is not built: Juvo does not aim by pixels.

**The owner then asked for everything still missing to be built, and tested by Claude first**
(2026-12-18, evening). Order to work in, one commit each:

1. [x] Skills (PLAN M5): save a finished task, match it, replay it, manage, import/export.
       Built and tested on the fake platform. Left: offering to update a skill after a
       fallback, parameters, and trying it in the real app.
2. [ ] The mascot's expressions. (The look is done: a light app over a full-window living sea
       and sky, at the owner's direction; no dark mode.)
3. [ ] OpenAI's rules for the ChatGPT button ("Manage usage" link, first-time notice).
4. [ ] Hearing through a Gemini key (their sound guide moved to a new API: read it first).
5. [ ] MCP server; the phone remote (SPEC §1.2 must change first).
6. [ ] Accessibility pass; user docs, privacy notice, Hindi UI text.
7. [ ] Real auto-update (needs a release to test against).

Cannot be done from here, whoever asks: notarization (needs the owner's Apple Developer ID),
the 32 GB benchmark (needs that machine), better Hindi and wake-word hearing (needs recordings
of real voices or other models, then measuring).

After that, the PLAN in order: Skills (M5), provider settings polish (OpenAI's button
guidelines), MCP server, the phone remote, signing, auto-update, performance pass, user docs.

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
- `src-tauri/src`: the app shell. `brain.rs` (conductor + which planner), `listening.rs`
  (talk key, speech, wake word), `accounts.rs` (sign-ins, keys, found programs, voice),
  `setup.rs` (model downloads, permissions), `bar.rs` (the bar's window), `tray.rs`,
  `overlay.rs`, `activity.rs`, `preferences.rs`. `--fixture` opens the test page.
- TypeScript UI in `src/`: `bar.ts` + `bar-start.ts` (the bar), `bar-main.ts` +
  `bar-window.ts` (its own window), `overlay.ts` + `spark.ts` (drawings over other apps),
  `choice.ts`, `accounts.ts`, `setup.ts`, `tryout.ts` (the Setup tab), `sky.ts` (the scene),
  `activity.ts`, `settings.ts`. Pages: `index.html`, `bar.html`, `overlay.html`, `fixture.html`.
- `tools/readme/build.mjs` (README drawings), `tools/shots/build.sh` (README screenshots, see
  `tools/shots/README.md`), `tools/mascot/build.mjs` (3D mascot).

## Things not yet verified at runtime

- On 2026-12-18 the built app was started on the 16 GB M1 for the first time, by Claude: it
  stays up, uses 100 MB and 0 % CPU when idle, and creates its three windows where they
  should be (one bug found and fixed: the bar's window slid off the top when it grew).
  Claude could not look at it: the IDE has no Screen Recording permission, so no screenshot.
- **The whole app as seen by a person**, on any OS: Setup, the bar's window (glass, focus,
  dragging, hiding), the menu-bar icon, the overlay (halo placement, the Spark), the sky scene.
- Every provider against the real service: ChatGPT sign-in, OpenRouter sign-in, API keys,
  speech through OpenAI and OpenRouter. All were tested with stand-in servers only.
- The real microphone, a real voice, and "Hey Juvo" (weak for Indian-English voices in tests).
- All Windows OS code: compiled and unit-tested in CI, never run.
- macOS capture and accessibility smoke tests need Screen Recording and Accessibility
  permission for the terminal/IDE.

## Open questions for the owner

See "Questions for owner" in `docs/PLAN.md`:

- running the bench suite on 16 GB and 32 GB machines
- raising the macOS minimum to 14
- the permission grants for the smoke tests
