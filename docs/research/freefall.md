# Competitor study: Freefall

Source: github.com/walidboulanouar/freefall (MIT), studied 2026-12-17 at commit `8fc22dd`.
This is a functional summary written in our own words. No code, prompts, UI text, assets or
wire formats were copied, and none may be. See the competitor study rule in `CLAUDE.md`.

## What it is

An open-source voice and screen agent. You speak or type a request; it watches the screen and
clicks, types and scrolls for you. macOS is the main platform (Swift menu-bar app, macOS 14+,
Apple silicon only). Windows and Linux clients are Rust and labelled preview. The planner and
safety logic run in a bundled Python "brain" process that the app talks to over a loopback
WebSocket.

## How it works

- **Capture:** ScreenCaptureKit, at most ~4 fps, long edge capped (~1280 px), JPEG. Frames are sent
  only when a coarse brightness-grid diff changes, plus a heartbeat about every second. Each
  frame carries a timestamp and the changed rectangle. Password fields are blacked out before
  encoding. If it can't tell whether the focused field is a password field, it holds the frame.
- **Private mode:** captures only one chosen app's windows, follows the app across displays, and
  never falls back to the full screen.
- **What the model sees:** one screenshot per turn plus metadata (cursor, held keys, task list,
  notes). Accessibility elements are listed as a numbered text table, but **only in Private
  mode**. In the default mode the model aims by pixels or a 0–1000 grid. Nothing is drawn on the
  screenshot.
- **Planner:** streams one text command per line. Pointer, keyboard, wait, open, say, done, task
  notes and drawing verbs, with element-ID forms for press/type/focus. Each line runs as soon as
  it is complete. Before an element action, the element is re-read and the action is refused if
  it changed ("stale target"). Repeated identical actions are skipped.
- **Limits:** short tasks by default (about 6 turns, 120 s, 600 output tokens per turn).
- **Decision model:** a fast side model answers bounded questions:
  - Is this speech for me?
  - Is the step done?
  - How risky is this action?
  - Does the plan need redoing?

  It falls back to an offline keyword heuristic.

- **Verification:** "done" is checked on a fresh frame. A watcher triggers a re-plan when the
  screen changes unexpectedly.
- **Instant commands:** anchored phrase patterns run with no model call, in roughly 20 ms. Examples:
  scroll, page, tabs, zoom, back/forward/reload, press a chord, click at the pointer, type, open,
  "again / a little more". English plus a little Spanish. Phrases that look like multi-step
  tasks go to the planner.
- **Modes:**
  - Dry-run: plans only.
  - Background: the default. Tries accessibility actions first, then input sent only to the
    target process, so the real pointer never moves.
  - Drive: real global input, opt-in.
  - Guide: points and draws only.
- **Safety gate** (very large, regex-based, fails closed when unsure), checked in this order:
  1. Hard-deny dangerous shell text typed anywhere.
  2. Always confirm delete, quit and close shortcuts, send shortcuts, and multi-line typing (each
     line break presses Return). Held modifiers are folded in, so "hold Ctrl" then "type w"
     counts as Ctrl+W.
  3. Ask the decision model for a risk score.
  4. Confirm if the target's own label is a risky word (Send, Delete, Pay…).

  Confirmation times out to "no". A client with no UI denies everything.

- **Stop and pause:** Esc twice within 1 s stops everything and releases held keys. User input
  interrupts in Drive mode. Its own injected events are tagged so they're ignored.
- **Voice:** push to talk (Ctrl+Space). Speech-to-text defaults to a cloud service; local ONNX
  Whisper/Parakeet models are optional. Spoken replies are optional. **No wake word.**
- **Memory:** recent tasks, "remember …" preferences, short per-app notes, a SQLite task list, and
  "routines" (saved portable steps, offered only after Private-mode tasks).
- **Extras:**
  - An MCP server so other agents can drive it through the same gate.
  - An always-on realtime "Live" mode (cloud, preview).
  - Six per-action latency clocks with replay and bench tools.
  - A diagnostics `doctor` command and a readiness file.
  - A practice dry run in onboarding that needs no key or permissions.

## Using people's AI subscriptions (studied 2026-12-18 at commit `278430a`)

- **ChatGPT plan: yes.** It runs the Codex CLI the user installed and signed in to, in
  app-server mode, and never reads its sign-in files. Codex's own tools are switched off, it
  gets one tool that hands back actions, and the step fails if Codex uses anything else. The
  executable must belong to the user or the system. macOS only so far; refused on Windows until
  they can check who owns the file.
- **Claude plan: no.** It notices a signed-in Claude Code but asks for an Anthropic API key,
  because it reads Anthropic's terms as not allowing other apps to use a Claude plan.
- **Gemini / Antigravity: no.** Also sends the user to an API key.
- **Why this does not settle it for Juvo:** Freefall is MIT-licensed and free. OpenAI allows the
  Codex route only for local or open-source apps and recommends "Sign in with ChatGPT" instead,
  which is what Juvo uses (`providers::chatgpt`).
- **Speech with a ChatGPT plan: no** (checked 2026-12-19 at commit `67d3757`). Its cloud
  speech-to-text needs a key: OpenAI (`gpt-4o-mini-transcribe`, the default), Groq, DeepSeek,
  Gemini or any OpenAI-style address. Without a key, or when that fails, it tries a downloaded
  local model, then Apple's own speech recognizer with on-device recognition forced on (a
  language the Mac cannot do on device is never sent to Apple).
- **Codex's realtime voice (checked 2026-12-19 in openai/codex at `8aedba0`):** the app-server
  has `thread/realtime/start`, `appendAudio`, transcript notifications and spoken output, all
  marked experimental and full of rollout switches. It is a voice conversation that hands work
  to Codex, not a transcriber, so it is the only way to reach a ChatGPT plan with sound, but not
  a stable one.

## Talk keys and the voice pipeline (studied 2026-12-19 at commit `67d3757`)

- **Keys:** push to talk is holding Ctrl+Space, or Ctrl+Shift+Space when macOS keeps
  Ctrl+Space for switching keyboard layouts (it reads the input-source settings to decide).
  No Fn key and no double-tap; a listen-only event tap is used for Esc twice and pausing.
  Juvo now has Fn (hold) and Right Option (twice) of its own design.
- **Partial transcripts:** while the key is held, what was said so far is transcribed about once a
  second; a partial that is clearly addressed to it can start the work before the key is
  released, and the final transcript corrects course.
- **Early transcription:** once the speaker has been quiet for a moment, the recording so far is
  transcribed at once; if only quiet follows until the release (or the end of the utterance),
  that transcript is used, so the release no longer adds a whole transcription to the wait. Talk
  again and it is thrown away. On by default only when speech-to-text stays on the computer.
- **End of speech:** an energy detector with a floor that follows the room and a hangover of
  at least 500 ms (shorter cut off words after a pause). A steady hum close to the microphone
  ends the utterance anyway once it stays level and well under the speech.
- **Ideas for Juvo:** early transcription and the hum escape are worth designing for Juvo's own
  `ears` and `wake` (added to the plan); acting on a partial needs care with Juvo's guard and is
  left for later.

## Windows lessons (from their Rust client): pitfalls to design for

- Per-monitor DPI awareness v2, so every coordinate is a physical pixel. Re-enumerate monitors
  each capture cycle.
- WGC: keep the D3D11 immediate context multithread-protected. Honour the row pitch. Skip 0×0
  frames (minimised or resizing windows). Cap the long edge, not the width (portrait monitors).
- Typing: one big Unicode `SendInput` burst drops and repeats characters in Windows 11 Notepad.
  Pacing per character works but is slow (~66 chars/s). Prefer `ValuePattern.SetValue`; use paced
  Unicode input only as a fallback.
- Keyboard layouts: release a held key on the layout it was pressed with. Map punctuation with
  the foreground window's layout.
- UIPI: input into elevated windows or the secure desktop is cut short silently. Detect the
  partial send, release held keys and report it. Low-level hooks don't see input meant for
  elevated windows, so warn the user that Stop may not work there.
- Hooks: run `WH_KEYBOARD_LL`/`WH_MOUSE_LL` on their own thread. Treat the hook thread dying as a
  Stop. Tag injected events (`dwExtraInfo`) so they can be told apart from the user's.
- Store apps live under ApplicationFrameHost. Attribute them through the CoreWindow child,
  matching both class and process. Windows Terminal hosts other programs. Explorer also owns the
  desktop and taskbar. Ignore cloaked windows (`DWMWA_CLOAKED`) and use extended frame bounds.
- Focus actions in background mode steal the foreground, so refuse or flag them.
- Socket read timeouts on Windows can break the socket. A `GetMessageW` result of −1 is not true.
- MAX_PATH breaks deep cargo target dirs. Smart App Control blocks unsigned DLLs, so sign
  everything.

## Where it is weak, and where Juvo wins

| Freefall                                                                                               | Juvo                                                                                                 |
| ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Cloud by default (planner, risk checks, speech-to-text). Risky clicks send a frame to a cloud decider. | **Fully local by default**: on-device VLM, STT, decision checks; works offline, no key.              |
| Element IDs only in Private mode; default aims by pixels.                                              | **Accessibility elements in every mode**, plus optional marks on the frame; pixels only as fallback. |
| No wake word; push to talk only.                                                                       | **"Hey Juvo"** wake word plus push to talk.                                                          |
| Python sidecar plus ~120 MB runtime; unsigned; Apple silicon only.                                     | **Single native Rust/Tauri app**, signed and notarized, Intel best-effort.                           |
| Windows: preview, CLI only, real input refused, no overlay or confirm UI, unsigned.                    | **Windows first-class**: same UI, overlays, confirm card, signed MSIX/MSI, auto-update.              |
| Short tasks (about 6 turns).                                                                           | Up to 40 steps with verify-and-re-plan.                                                              |
| Run logs store typed text in plain form.                                                               | **Audit log never stores typed text, screen content or audio.**                                      |
| Commands English (plus a little Spanish).                                                              | **English (US/UK/CA/IN) and Hindi**, instant intents in both.                                        |
| Routines only after Private-mode tasks; search-style steps.                                            | **Skills from any successful task**, UI selectors, per-step fallback, import/export.                 |
| Confirmation capped at 10 s, no countdown detail.                                                      | Confirm card shows exactly what will happen, 10 s countdown, default cancel.                         |
| One monitor per session.                                                                               | Multi-monitor aware capture and targeting.                                                           |
| No IME handling; UIA polled as bulk snapshots.                                                         | IME-aware typing; UIA/AX change events (planned).                                                    |

## Ideas adopted into Juvo's plan (re-designed from scratch)

- Mask secure fields in frames before any model sees them; hold the frame when unsure.
- Re-check the target element just before acting ("stale target"); skip repeated identical
  actions.
- Middle input tier between accessibility actions and global input: input sent only to the
  target process (macOS per-process events, Windows window messages), so the pointer never moves.
- Guard rules: hard-deny dangerous shell text; always confirm quit/close/send shortcuts and
  multi-line typing; fold held modifiers into later keys; confirm when the target's label is a
  risky word; fail closed.
- Local decision checks (step done, needs re-plan, risk, addressed-to-Juvo) with a heuristic
  fallback.
- Heartbeat frames and changed-region reporting; long-edge cap.
- Per-action latency clocks and a replay/bench tool, with no content logged.
- Diagnostics ("Juvo doctor") and a readiness report for onboarding and support.
- Practice dry run in onboarding that needs no permissions.
- Per-app notes and explicit "remember …" preferences, kept local.
- Optional MCP server so other agents can ask Juvo to act, always through `guard/`.

## Its pointer companion (studied 2026-12-20 at commit `67d3757`)

- Freefall does not replace the system pointer. It draws its own companion in a click-through overlay panel per screen (screen-saver level, all Spaces, kept out of capture) and moves it on a 60 Hz timer.
- While nothing is running it follows the user's pointer, resting a little below and to the right of it with a springy catch-up; it stops following while working or waiting for an answer. Acting, it flies to the target along an arc with a short trail, then the click happens on landing, and it returns to the pointer afterwards. It breathes when idle, shakes on an error, and has a "Follow my cursor when idle" switch (on by default) and a pointer speed setting.
- It reads the pointer's place every frame (no permission needed for that).
- Juvo's take (own design, 2026-12-20): the Spark rides beside the pointer while Juvo runs, set in Settings → Display, on by default. The pointer's place is read about 60 times a second by a Rust thread and sent to the overlay only when it moved, so a still mouse costs nothing; the page eases the Spark after it (CSS), and the slower flight to a target is the one Juvo already had.
