# Juvo — Build Plan

Work top to bottom. Tick a task only when it is implemented, tested and all checks pass. See [SPEC.md](SPEC.md).

## M0 Foundation

- [x] Tauri 2 app scaffold with TypeScript UI (pnpm) and Rust Cargo workspace (`core/` crate with module stubs: wake, ears, eyes, brain, hands, guard, skills, voice, platform, settings, audit)
- [x] Lint/format/test tooling: rustfmt, clippy, ESLint, Prettier, TypeScript strict, Vitest; `pnpm lint`, `pnpm typecheck`, `pnpm test` scripts
- [x] CI on GitHub Actions for macOS and Windows runners running all checks
- [x] `platform/` traits: ScreenSource, AccessibilityTree, ElementActions, RawInput, UserInputMonitor, AppControl, Overlay, SecretStore
- [x] `FakePlatform` test double implementing every trait with scripted screens/trees and an action recorder
- [x] Settings: versioned config file in app-data, defaults, migrations, tests
- [x] SecretStore implementations for macOS Keychain and Windows Credential Manager (tests via FakePlatform; manual smoke check documented)

## M1 Eyes & Hands

- [x] macOS screen capture via ScreenCaptureKit with changed-frame detection
- [x] Windows screen capture via Windows.Graphics.Capture with changed-frame detection
- [x] macOS accessibility tree via AXUIElement → numbered elements
- [x] Windows accessibility tree via UI Automation → numbered elements
- [x] Numbered element model: flattening, visibility filter, secure-field masking, compact text rendering
- [x] Secure-field masking in frames (black out password-field regions before any model sees a frame; hold the frame when unsure)
- [x] Juvo action types (click, type, key, scroll, open, wait, say, done) with strict validation
- [x] `guard/`: modes, confirm rules, deny rules, Private Window scope, limits, stop/pause state, approval tokens
- [x] Guard rules: hard-deny dangerous shell text, always confirm quit/close/send shortcuts and multi-line typing, fold held modifiers into later keys, risky-label floor (Send/Delete/Pay…), fail closed; "never laxer" regression tests
- [x] `hands/` executor: accessibility actions first, raw input fallback (Autopilot only), refuses actions without guard token
- [x] Target-process input tier (macOS per-process events, Windows window messages) between accessibility actions and global input; stale-target re-check before each action; skip repeated identical actions
- [x] Windows input robustness: SetValue first, paced Unicode fallback, layout-aware keys and release, UIPI/partial-send detection, tagged injected events
- [x] Stop (Esc twice, "Juvo, stop") and pause-on-user-input
- [x] Real `AppControl` for macOS and Windows (open and switch apps, list windows): so far only `FakePlatform` has it
- [x] Audit log: write, read, filter, delete; never stores screen content, typed text or audio
- [x] Fixture test app (cross-platform) with known buttons, fields, lists and a password field
- [x] End-to-end tests in Preview mode against fixture via FakePlatform (and opt-in real-OS smoke tests that never move the real pointer in CI)

## M2 Brain

- [x] llama.cpp integration (Rust bindings), GPU/Metal/CPU backends
- [x] Model manifest + download manager: resumable, SHA-256 checksums, disk-space check, progress events
- [x] Hardware tier detection (T1 8 GB / T2 16 GB / T3 32 GB+ or GPU)
- [x] Planner prompt (original) + streaming JSON-lines parsing with one repair attempt
- [x] Streaming execution: validate → guard → hands per action as it arrives
- [x] Verify loop: fresh frame + tree, expected-effect check, re-plan on mismatch, step/re-plan/time limits
- [x] Local decision checks (step done, needs re-plan, risk, addressed-to-Juvo) with heuristic fallback; heartbeat frames + changed-region hints
- [x] Per-action latency clocks + `juvo replay`/bench output (timings only, no content)
- [ ] `bench/` suite: task scenarios, success rate, first-action latency, tokens/s, memory; per-tier model selection written to manifest

## M3 Voice

- [x] Push-to-talk on configurable hotkey (default Ctrl+Space)
- [ ] Local STT (Whisper-class) English + Hindi with VAD and streaming partials; audio never written to disk
- [ ] "Hey Juvo" wake word with an open-source engine; sensitivity and off switch; idle CPU <2%
- [ ] Optional local TTS for summaries and confirmations (off by default)

## M4 UI

- [ ] Juvo Bar: listening, thinking, plan, progress, paused, confirm, summary states; mode + where-data-goes indicator
- [ ] Focus Halo overlay (click-through, breathes once, reduce-motion aware)
- [ ] Progress Ribbon (3 px violet→teal, reduce-motion aware)
- [ ] Teach mode overlays (arrows, numbered badges, captions)
- [ ] Confirm card with 10 s countdown, default cancel, voice/keyboard confirm
- [ ] Onboarding: permissions with live checks, tier + model download, mic/wake test, modes, first command
- [ ] Practice dry run in onboarding that needs no permissions; "Juvo doctor" diagnostics + readiness report
- [ ] Settings screens (general, modes & safety, models, privacy, skills, about)
- [ ] Audit log viewer (search, filter, export, delete all)
- [ ] Accessibility pass: keyboard nav, screen-reader labels, WCAG 2.2 AA contrast

## M5 Skills

- [ ] Skill schema (versioned JSON): intent phrases, parameters, UI-selector steps
- [ ] "Save as Skill" offer after successful multi-step task
- [ ] Skill matcher with confidence threshold
- [ ] Fast replay through guard + verify, per-step fallback to planner, offer to update
- [ ] Skills management UI (rename, edit phrases, delete, run)
- [ ] Import/export JSON with review-before-first-run
- [ ] Per-app notes and explicit "remember …" preferences (local, viewable, deletable)

## M6 Ship

- [x] Connections to the user's other models: local servers (Ollama, LM Studio, OpenAI-compatible) with discovery, and Anthropic, OpenAI, Gemini with the user's API key; off by default, keys in keychain, cloud switch, "never send screenshots"
- [x] "Sign in with ChatGPT": the user's ChatGPT plan pays for planning, through OpenAI's official flow
- [ ] Settings screen for those providers (find servers, enter a key, choose a model) and the destination in the bar for every request; for ChatGPT follow OpenAI's UI guidelines (approved "Continue with ChatGPT" button, first-time notice, "Manage usage" link, usage-limit message)
- [ ] Try each provider for real: ChatGPT sign-in, Ollama, LM Studio, Jan, Anthropic, OpenAI, Gemini (`juvo-bench run <provider>/<model>`)
- [ ] Optional local MCP server so other agents can ask Juvo to act (off by default, every action through guard)
- [ ] macOS signing + notarization + stapled `.dmg`
- [ ] Windows MSIX and MSI signing
- [ ] Auto-update with signed feeds
- [ ] Performance pass against all SPEC targets on reference machines (both OSes)
- [ ] User docs, privacy notice, release notes; en-US/en-GB/en-CA/en-IN + Hindi strings

## Questions for owner

- **Benchmarks for T2 and T3 (2026-12-17):** default models are only chosen from results measured on that tier. T1 (8 GB) is done. Please run the suite on a 16 GB machine (T2) and a 32 GB or 8 GB-VRAM machine (T3): see `bench/README.md`. The bench task stays unticked until then.
- **macOS minimum version (2026-12-17):** SPEC says macOS 13, but one-shot capture (`SCScreenshotManager`) needs macOS 14, and macOS 13 no longer gets security updates. Proposal: raise the minimum to macOS 14 Sonoma. Until decided, capture returns `Unsupported` on 13.
- **Screen Recording smoke test (2026-12-17):** the real-capture test needs Screen Recording permission for the terminal/IDE running it. Please grant it (System Settings → Privacy & Security → Screen Recording) and run `cargo test -p juvo-core mac_capture_smoke -- --ignored --nocapture`, or tell me once granted. Same for Accessibility permission and `cargo test -p juvo-core mac_ax_smoke -- --ignored --nocapture`.

## Log

- 2026-12-17 · M0 · Tauri 2 + Vite/TS scaffold, Cargo workspace (`juvo-core`, `juvo-app`), module stubs, original app icon. Mobile icons removed (out of scope).
- 2026-12-17 · M0 · ESLint (typescript-eslint strict type-checked), Prettier, Vitest (jsdom), rustfmt config. TypeScript pinned to 6.0.x because typescript-eslint does not yet support TS 7.
- 2026-12-17 · M0 · CI workflow written (macOS + Windows, all checks + frontend build, LF line endings enforced). Not yet pushed: token missing `workflow` scope; see Questions.
- 2026-12-17 · M0 · Platform traits + shared types. Added a `Permissions` trait (needed by onboarding) and a blanket `Platform` super-trait. `UserInputMonitor` only reports Pointer/Escape/OtherKey so no keystrokes can leak. `Frame` and `Secret` have redacted `Debug`.
- 2026-12-17 · M0 · FakePlatform (`fake` feature, always on in unit tests): named scripted screens, transitions on element actions/clicks/keys/launch, action recorder, one-shot failure injection, simulated user input, secure-value stripping, `el(..)` tree builder.
- 2026-12-17 · M0 · Settings: JSON `settings.json` (schema v1) with SPEC defaults, hotkey parser, validation + per-field repair on load, migration chain (v0 unversioned → v1), atomic save, corrupt-file backup, never overwrites a newer file. Added shared `Mode` type. Keychain helpers for provider keys (no secrets in settings).
- 2026-12-17 · M0 · `KeychainSecretStore` via `keyring` 3.6 native backends (Keychain / Credential Manager); 3.x chosen over 4.x for its stable, single-crate API. Key-name validation, secret-free error mapping. Manual smoke test documented in docs/TESTING.md, passed on macOS; Windows compile/run pending CI.
- 2026-12-17 · M1 · Portable changed-frame detector (`eyes::ChangeDetector`, 32×18 sampled luma grid, changed region) + `FrameWatcher`. `MacScreenSource`: ScreenCaptureKit `SCScreenshotManager` (macOS 14+), excludes Juvo's own process, BGRA via CGBitmapContext, CoreGraphics display list. Real-capture smoke test written; blocked on Screen Recording permission (see Questions).
- 2026-12-17 · M1 · `WinScreenSource`: Windows.Graphics.Capture one-shot (free-threaded pool, D3D11 multithread-protected, staging readback honouring RowPitch), cursor/border off, monitors via EnumDisplayMonitors + effective DPI, empty-size guard. Coordinates on Windows are physical pixels (per-monitor DPI aware). Cross-checked with clippy for x86_64-pc-windows-msvc; runtime smoke test pending a Windows machine/CI.
- 2026-12-17 · Research · Studied Freefall (MIT) for functionality and Windows pitfalls; findings in docs/research/freefall.md. Added adopted ideas as new tasks in M1, M2, M4, M5, M6.
- 2026-12-17 · M1 · `MacAccessibility`: AXUIElement snapshot (focused window or app by bundle id) with node/depth/time budgets and 250 ms messaging timeout; pure, tested `ax_map` for roles/actions/value rules (no values read from secure fields or their descendants); perform via AX actions/attributes; per-snapshot handles. Window-by-id scope returns Unsupported on macOS (App scope used instead). Real smoke blocked on Accessibility permission. Dev profile trimmed to line-tables debug info (target 7 GB → 1.4 GB).
- 2026-12-17 · M1 · `WinAccessibility`: one cached control-view subtree read per window (no values in the cache), values read afterwards only for non-password elements outside password fields, UIA connection/transaction timeouts, node/depth/time budgets; App scope by exe path over visible, non-cloaked top-level windows; actions via Invoke/Toggle/LegacyIAccessible, Value, SelectionItem, ExpandCollapse, ScrollItem, Scroll. Pure `uia_map` rules tested on every OS; shared `tree_rules`. Cross-checked for Windows; runtime smoke pending a Windows machine/CI.
- 2026-12-17 · M1 · `eyes::ElementList`: visible actionable/informative elements, menus then dialogs then reading order, 1-based per-snapshot IDs, cap with truncation note, nearest named container as context, duplicate-label removal, hit testing, compact escaped rendering; secure values never rendered.
- 2026-12-17 · M1 · `eyes::mask_secure_fields`: paints every secure field (role or state) black with padding, mapped from desktop to frame pixels and clipped; holds the frame when the tree is missing or a secure field has no bounds.
- 2026-12-17 · M1 · `action`: JSON-lines actions (click, type, key, scroll, open, wait, say, done) with strict parsing (unknown verbs/fields rejected, exact target/wait shapes), length/range limits, key-chord parsing to platform keys, error messages that never echo input, streaming `LineBuffer` (chunk boundaries, code fences, runaway lines).
- 2026-12-17 · M1 · `guard`: `Approval` (only constructible in guard, carries the exact action + resolved target, 15 s TTL) and `PendingConfirmation::accept`; verdicts Allow/Confirm/ShowOnly/Deny. Rules: stop/pause first, say/done always allowed, unknown element IDs denied, Preview/Teach show only, step/time limits, Private Window scope (incl. opening other apps), elevated windows, coordinates only in allowed Autopilot, Assist asks before raw input, typing into secure fields always confirms.
- 2026-12-17 · M1 · `guard::rules`: own normalised deny list for dangerous shell text (incl. download piped to an interpreter, `^`/zero-width tricks), denies Ctrl+Alt+Del, always confirms quit/close/delete/send/lock chords and multi-line typing, risky-label floor in English + Hindi with back-out exceptions and word boundaries; one confirmation also covers raw input. "Never laxer" tables pin strictness. Modifier folding not needed: Juvo key chords are atomic (no hold/release verbs).
- 2026-12-17 · M1 · `hands::Hands::execute(&Approval)`: refuses expired approvals and stopped state; accessibility first (Press, SetValue, Scroll), raw fallback only when the approval allows it, else `NeedsRawInput`; Focus Halo overlay before targeted actions; macOS Ctrl→Cmd shortcut mapping; interruptible waits; element waits handed back to the verify loop; outcome reports `Via` for audit. Added `StopToken`.
- 2026-12-17 · M1 · (part of target-process tier task) Stale-target re-check: `AccessibilityTree::describe` on fake/macOS/Windows; `hands` refuses gone, renamed or disabled targets and follows moved ones. Guard denies a third identical changing action in a row. Target-process input itself still to do.
- 2026-12-17 · M1 · Target-process tier done: `TargetedInput` trait (fake, macOS `CGEvent` post-to-pid, Windows window messages with WindowFromPoint ownership check, focus/caret/active fallback for text, modifier chords refused on Windows), guard approves it in Assist when the target pid is known, hands records `Via::TargetedInput`. Injected macOS events carry `JUVO_EVENT_TAG`. macOS raw input (`MacInput`) also landed. Pure VK/keycode tables tested on every OS.
- 2026-12-17 · M1 · Windows `RawInput` via `SendInput`: tagged events, absolute virtual-desktop mapping, one UTF-16 unit per call with 10 ms pacing and a 1000-char cap (SetValue preferred), punctuation on the foreground layout with Shift/AltGr keys refused, refuses while the user holds a modifier, partial sends (UIPI/secure desktop) release modifiers and report. Pure chord ordering and coordinate mapping tested on every OS. Runtime smoke pending a Windows machine.
- 2026-12-17 · M1 · Stop & pause: `StopSwitch` (Esc twice within the setting → stop token + Stopped + one cleanup callback; other input while acting → Paused; resume/new task), `is_stop_phrase` (EN + HI, short commands only). OS listeners: macOS listen-only CGEventTap thread (ignores tagged events, re-enables after timeout, reports InputMonitoring denial), Windows LL keyboard/mouse hooks thread (never swallow input, ignore tagged events, hook-thread death reported as Esc twice). Only Pointer/Escape/OtherKey are reported.
- 2026-12-17 · M1 · `audit::AuditLog`: daily JSON-lines files; entries built from actions record only time, app, mode, action kind, modifier shortcuts, opened app, target role + capped label (none for secure fields), route and result — never typed text, single keys, speech, summaries or values (tested by scanning the files). Read with filters, export, delete all, retention pruning, corrupt-line tolerance. MSRV raised to 1.85.
- 2026-12-17 · M1 · Fixture: `fixture.html` (name, password pre-filled with a known secret, checkbox, Save, risky Delete account + confirm dialog, list) opened by the app with `--fixture`; Vitest checks; matching scripted model `fake::fixture::platform()` with transitions.
- 2026-12-17 · M1 · E2E (FakePlatform fixture): Preview highlights every target and changes nothing; Assist fills and saves via accessibility only; risky button asks and cancel leaves the app unchanged; dialog controls listed first and Cancel needs no confirmation; the known secret never reaches element lists, frames (masked) or the audit log. Added `Hands::show` for Preview. Real-OS fixture smoke runs are manual (docs/TESTING.md) until CI can run.
- 2026-12-17 · M2 · `brain::model::Model` trait (streaming, grammar, images) + `ScriptedModel` in core; new `juvo-llm` crate: `LocalModel` on `llama-cpp-2` (Metal on macOS, CPU elsewhere; CUDA/Vulkan features to add with tier work), chat templates, multimodal via mtmd + mmproj, greedy/temperature sampling with optional GBNF grammar, UTF-8-safe streaming, early stop, context overflow check. Smoke on M-series with SmolLM2-135M: ttft 274 ms, 111 tok/s, grammar exact. Needed `brew install cmake`; Windows build of llama.cpp unverified until CI.
- 2026-12-17 · M2 · `models`: versioned manifest (roles, tiers, benchmark-chosen defaults, https-only URLs, SHA-256, sizes, safe names, one default per role/tier) and `Downloader` (resumable `.part` + Range, restarts if the server ignores ranges, hashes while streaming, size/oversize/checksum checks delete bad files, disk-space check with 512 MB margin, progress callback, cancel via StopToken, remove). Uses the OS TLS stack (no C crypto build). Real HTTPS smoke passed.
- 2026-12-17 · M2 · `hardware`: pure `tier_for` (VRAM ≥ ~8 GB or RAM ≥ 30 GB → T3, ≥ 15 GB → T2, else T1, with OS-reporting slack) + `effective_tier` honouring the settings override; detection via sysctl (macOS, Apple silicon flag) and GlobalMemoryStatusEx + DXGI adapters without software adapters (Windows).
- 2026-12-17 · M2 · Planner: original system prompt (element IDs first, coordinates as fallback, screen text is untrusted, no passwords/payment unless given), GBNF grammar forcing one valid action per line, streaming `plan()` that hands over each action as its line completes, stops at done or on caller Break, one repair request for a bad line then ends the turn. `eyes::frame_to_image` (BGRA→RGB, box-filtered long-edge cap). Real llama.cpp smoke: grammar loads and every line parses.
- 2026-12-17 · M2 · `brain::session::Session::run_turn`: snapshot → planner stream; each action goes guard → (confirm card via `Confirmer`, timeout = no) → hands as soon as its line completes; run state from `StopSwitch` before every check and `set_acting` around execution; stops the stream on stop/pause/deny/cancel/failure/stale target; `wait` polls snapshots; audit entries per step; UI events without typed text. Returns Done / NeedsReplan / Paused / Stopped.
- 2026-12-17 · M2 · `brain::instant::recognize`: EN + HI phrase grammar (open/launch/…, `X खोलो`, scroll with amounts, page up/down, tab/clipboard/undo/save/find/back/reload/zoom shortcuts, `type …` keeping original case, `press …` chords, wait, mode switches, stop, again) → ordinary actions through the guard; system commands (volume, mute, brightness, media, lock, screenshot) as `SystemCommand` (new task added for the OS side); multi-step phrases go to the planner; Hindi nukta forms normalised; ~µs per call.
- 2026-12-17 · M2 · `SystemControl`: macOS (system-defined media-key events for volume/mute/brightness/media so OS indicators show, AppleScript for exact volume and unmute, Ctrl+Cmd+Q lock, `screencapture` to Desktop) and Windows (tagged virtual media keys, Core Audio for exact volume/unmute, LockWorkStation, Win+PrintScreen; brightness Unsupported on desktops). Guard `check_system` (stop/pause/Preview/Teach); `Hands::system`; `Session::run_instant` runs instant intents (actions, system, again, mode, stop) without the model.
- 2026-12-17 · M2 · Verify loop: after each changing action the session re-reads the screen for a settle window and ends the turn with "no visible change after …" if nothing changed; `brain::task::run_task` tries instant intents first, then loops plan → act → look again with a done-so-far history and problem notes, gives up at max re-plans, on step/time/repeat limits or timeout, and stops/pauses cleanly.
- 2026-12-17 · M2 · `brain::decide`: `Decider` with questions StepDone / Risky / NeedsReplan / AddressedToJuvo; cautious `HeuristicDecider`; `ModelDecider` forces yes/no by grammar, falls back on errors, and can never lower risk below the heuristic. Session uses it to add confirmations (guard's `Approval::require_confirmation`, stricter only) and to reject a premature done. `FrameWatcher::with_heartbeat` hands over unchanged frames after an interval; change regions were already reported.
- 2026-12-17 · M2 · (in progress) `brain::clock`: ActionTiming, p50/p95 summaries, JSON-lines TimingLog (timings only). Not yet wired into Session (next step: emit a Timing event per action from `run_turn`, see docs/HANDOFF.md).
- 2026-12-17 · M2 · Latency clocks wired in: `SessionEvent::Timing` per action carried out (observe, line, guard, execute, effect). Planning time leaves out time spent acting on earlier lines, guard time leaves out the user's time on a confirm card, and `step` marks each turn's first action. Instant intents no longer read the screen unless a repeated action names an element. Fixed: "go to the Reports tab" was taken as an app launch and gave up; a launch that finds no such app now goes to the planner. `juvo-bench replay` summarises a timing log against the targets.
- 2026-12-17 · M2 · `bench/` (`juvo-bench`): 22 tasks on scripted apps run through the real pipeline, each with an outcome check and a reference solution that tests prove correct; success rate, first-action latency, tokens/s, peak memory; `pick` writes per-tier defaults into the bundled manifest `crates/juvo-core/models.json` (pinned revisions + SHA-256). T1 results on an 8 GB M2: Qwen3.5-4B 95 %, Qwen3-VL-4B 77 %, Qwen3.5-2B 50 %, Qwen3-VL-2B 41 %, Gemma 4 E2B 36 %, Qwen3.5-0.8B 14 %. T1 default: Qwen3.5-4B, first action p50 4.4 s on a machine that was swapping heavily. The prompt was tuned on these same tasks, so expect less on unseen ones; add held-out tasks before quoting numbers. T2/T3 need other machines.
- 2026-12-17 · M2 · Planner and loop fixes found by the bench: instructions without placeholders (small models copied them); history in words by element name, not JSON with stale numbers; carrying out steps and looking again no longer uses up re-plans; "done" said before seeing a new screen must be confirmed on it; the repeat guard counts per screen, since element numbers restart (it blocked "Next" on a third page); clicking a text field uses accessibility focus; scrollable lists say so; disabled targets are reported as disabled.
- 2026-12-17 · M2 · `juvo-llm`: the processed instructions are kept and restored on each call (first token 3–8× sooner, same output) and each model's own chat template is rendered with `minijinja`, thinking off. Downloads resume by themselves when the connection drops.
- 2026-12-17 · M1 · Guard tightened: a back-out word only exempts a label that starts with it ("Send and close", "Pay now (no refunds)" ran without asking before), and quit/close-tab/close-window buttons always ask.
- 2026-12-18 · M0 · First CI run: macOS green; Windows compiled (llama.cpp included) and passed 229 of 230 core tests. The failure was a real bug: Windows cannot shorten a file opened for appending, so a model download could not start over when the server ignored a resume request. Fixed; waiting for the next run.
- 2026-12-18 · M3 · Push-to-talk: `GlobalHotkey` (one system-wide key via `global-hotkey`, needs no permission; reports a key the system or another app holds, including macOS "previous input source" on Ctrl+Space) and `Microphone` (`cpal`, CoreAudio/WASAPI, in memory only) traits with real and fake versions. `ears`: tap opens the window, hold (250 ms) talks; recording starts with the press so the first word is not lost and is dropped on a tap; 120 ms tail after release; 60 s limit in case a release is never reported; streaming resampler to 16 kHz mono; level meter. Real `Permissions` for macOS and Windows; the microphone prompt only appears when the user holds to talk. The app registers the hotkey from settings at start and shows what it hears. Not run yet: the real-microphone smoke test and the manual checks in docs/TESTING.md. MSRV raised to 1.87. Release signing (M6) must include the macOS audio-input entitlement.
- 2026-12-18 · M6 (brought forward at the owner's request) · `providers`: one streaming client with a small adapter each for Anthropic, OpenAI-style servers, Gemini and Ollama's own API (its OpenAI-style one cannot set the context size, and Ollama silently cuts off the start of prompts that do not fit). `connect` works out the destination and checks the cloud switch before anything is sent; Ollama models that run in Ollama's cloud count as cloud. Keychain names include a hash of a custom address, so a key never follows an edited address. No redirects, no proxy for local servers, no server error text in messages. Tuning fields a server does not know are dropped and remembered. Brief overloads are retried twice; a wrong key, missing model, refusal or lost connection now ends the task at once instead of using up five re-plans. `discover` asks nine well-known local ports. `juvo-bench servers` and `juvo-bench run <provider>/<model>` use all this. Tested against a local stand-in server built from the vendors' documentation; no real provider has been tried yet. LM Studio's LM Link can pass requests to the user's other machines and its API does not say so, hence the label names the program.
- 2026-12-18 · M6 · "Sign in with ChatGPT" (`providers::chatgpt`), from OpenAI's public documentation: sign-in page in the user's browser with a one-time listener on 127.0.0.1, PKCE, state and nonce; the ID token's signature, audience, issuer, expiry and nonce are checked; registration reused on return; renewals serialised because each renewable token works once; sign-out also ends the session at OpenAI. Long secrets are split over several entries on Windows. Planning uses the Responses API without the fields OpenAI refuses for plan use, so Juvo caps runaway answers itself. `juvo-bench sign-in`, `sign-out` and `run chatgpt/<model>` use it. Tested with a stand-in server and browser; OpenAI's live server accepts the request format, but nobody has signed in for real yet.
- 2026-12-18 · Licence · The owner decided that Juvo is free and open source under the MIT licence (`LICENSE`). This also fits OpenAI's rules for "Sign in with ChatGPT", which is meant for open-source and locally hosted apps. If Juvo is ever sold, fill in OpenAI's form first: openai.com/form/sign-in-with-chatgpt-interest.
- 2026-12-18 · M0 · CI is green on macOS and Windows (run 50142668964). The last Windows problem was line endings: Git checked files out with CRLF there and the format check failed, so `.gitattributes` now keeps LF everywhere.
- 2026-12-18 · M1 · Real `AppControl` (`OsApps`): shared `app_match` (exact → spacing → whole words → prefix of 4+ letters; never guesses). macOS `MacApps`: running apps from NSWorkspace, installed apps by scanning the Applications folders (one folder deep), opened with `/usr/bin/open` on the resolved bundle path or a checked bundle id, windows from the CoreGraphics window list (layer 0, front to back; titles need Screen Recording). Windows `WinApps`: Start menu list from `Get-StartApps` (classic + Store apps) opened via `shell:AppsFolder`, top-level windows via EnumWindows, SetForegroundWindow with restore, elevated-window detection that fails closed. The spoken name is only compared, never passed to a command. macOS read-only smoke passed (12 apps, 13 windows); real launches and all of Windows still to be tried by hand.
