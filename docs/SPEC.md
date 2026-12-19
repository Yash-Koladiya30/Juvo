# Juvo — Product Specification

> **Juvo** (from Latin _iuvo_, "I help") is a local-first voice and screen assistant that operates your Mac or Windows PC for you.

Status: v1 draft · Owner: product owner · Markets: United States, United Kingdom, Canada, India

---

## 1. Summary

Juvo listens for a spoken or typed request ("Hey Juvo, attach the latest invoice PDF to a reply to Priya"), looks at the screen, plans the steps, and carries them out by clicking, typing and navigating apps the way a person would. It shows what it is about to do, does it, checks the result and reports back.

Juvo can run **entirely on the user's device**: no account, no API key, no internet needed. It can also plan with a model the user already has (their ChatGPT plan, an API key, a program on their computer). The user chooses at first run; there is no hidden default, and Juvo has no servers of its own.

### 1.1 Principles

1. **Local first, the user's choice.** Everything works offline on supported hardware. At first run the user picks who does the thinking: this computer (private, one download) or their own account (quick to start, screen content goes to that company). Nothing leaves the device unless the user chose it, the UI always says where data is going. Speech is recognised on the device unless the user picks an account to do it.
2. **The user is in charge.** Juvo stops instantly when asked, pauses when the user touches the mouse or keyboard, and asks before anything consequential.
3. **Fast where it can be.** Simple commands run without any model call. Complex tasks start acting within about a second and a half.
4. **Accessibility before pixels.** Juvo targets real UI elements through the OS accessibility APIs. Raw coordinates are a last resort.
5. **Learns from success.** A task done once can be saved and replayed quickly as a Skill.
6. **Both platforms are first-class.** macOS and Windows get the same features, quality and test coverage.

### 1.2 Non-goals for v1

- Linux, iOS, Android, ChromeOS.
- Multi-user or team features, cloud sync, accounts.
- Running unattended on schedules (Juvo acts only on a live user request).
- Operating remote machines.
- Languages other than English and Hindi for speech.

---

## 2. Users and use cases

### 2.1 Target users

| Persona                    | Need                                                                                          |
| -------------------------- | --------------------------------------------------------------------------------------------- |
| **Busy professional**      | Offload repetitive multi-app chores (file this, reply to that, fill this form).               |
| **Accessibility user**     | Motor or vision limits make mouse-heavy work slow or painful; voice-first control of any app. |
| **Less technical user**    | Wants to be _shown_ how to do something (Teach mode) rather than search for help.             |
| **Privacy-conscious user** | Wants an assistant that does not send screen or voice to a server.                            |

### 2.2 Example requests

- "Open Settings and turn on dark mode."
- "Mute." / "Volume to 30." / "Open Spotify." _(instant intents, no model)_
- "Rename the files in this folder to include today's date."
- "Copy the totals from this spreadsheet into a new email to my manager." _(confirm before send)_
- "Show me how to add a page number in Word." _(Teach mode)_
- "Hey Juvo, do my weekly report." _(saved Skill)_
- Hindi: "स्क्रीनशॉट लो" ("take a screenshot").

---

## 3. Platforms and requirements

|                 | macOS                                       | Windows                                                |
| --------------- | ------------------------------------------- | ------------------------------------------------------ |
| Minimum OS      | macOS 13 Ventura                            | Windows 10 22H2 (Windows 11 recommended)               |
| CPU             | Apple silicon (M1+); Intel best-effort      | x86-64 with AVX2; ARM64 best-effort                    |
| RAM             | 8 GB minimum, 16 GB recommended             | 8 GB minimum, 16 GB recommended                        |
| Screen capture  | ScreenCaptureKit                            | Windows.Graphics.Capture                               |
| Accessibility   | AXUIElement                                 | UI Automation                                          |
| Synthetic input | CGEvent                                     | SendInput                                              |
| Permissions     | Screen Recording, Accessibility, Microphone | Microphone; UIAccess where needed for elevated windows |
| Packaging       | Signed + notarized `.dmg`                   | Signed MSIX and MSI                                    |

Juvo must never act on elevated/admin windows without telling the user it cannot or asking them to complete that step.

---

## 4. Interaction model

### 4.1 Invocation

- **Wake word:** "Hey Juvo" (on-device, open-source engine, can be turned off).
- **Push-to-talk / hotkey:** `Ctrl+Space` by default, configurable. Tap to open the Juvo Bar for typing; hold to talk.
- **Fn and Right Option:** on a Mac, holding Fn talks like holding the talk key (a short press does nothing: macOS has its own use for it, and Fn with another key is a shortcut, not a request). Pressing Right Option (Right Alt on Windows) twice quickly listens for one request hands-free and stops when the user stops speaking, as after "Hey Juvo". Windows never sees Fn. On macOS both need Input Monitoring. Juvo is told only that these keys went down or up and that some other key was pressed, never which one; nothing is held back from the app in front.
- "Hey Juvo" is optional: with any of the keys above the user just says the request.
- **Live:** one switch in the menu-bar panel (and in Setup). Juvo then keeps listening and takes anything said as a request, with no key and no "Hey Juvo", also other people and videos. Off by default; once on it stays on, also after a restart, until it is switched off. Risky steps still ask, and "Juvo, stop" still stops.
- **Typed input:** the Juvo Bar accepts text at any time.
- **Menu-bar / notification-area icon:** a click opens Juvo's own panel (in Juvo's light glass, not the system's menu): what Juvo is doing, a field to type a request, the mode, Stop, and the way to Setup, Skills, Activity and Settings. After Setup Juvo lives there: at start there is no window and no Dock icon unless Setup still needs something.

### 4.2 Modes

| Mode          | What Juvo does                                                                                                                                                | Input it uses                   | Default |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------- | ------- |
| **Preview**   | Plans and highlights each target with the Focus Halo; performs nothing.                                                                                       | None                            | —       |
| **Assist**    | Acts through accessibility APIs (press, set value, focus, invoke) without taking the user's mouse pointer. Falls back to asking if an action needs raw input. | Accessibility actions           | **Yes** |
| **Autopilot** | Uses the real mouse and keyboard when accessibility cannot do the job. Opt-in per session or in settings.                                                     | Accessibility + synthetic input | —       |
| **Teach**     | Draws arrows, numbered labels and short captions showing the user how to do the task. Never clicks or types.                                                  | None                            | —       |

The current mode is always visible in the Juvo Bar and can be switched by voice ("Juvo, teach me") or click.

### 4.3 Lifecycle of a request

1. **Listen** — waveform in the bar; live transcript.
2. **Understand** — instant intent or Skill match, otherwise planner.
3. **Plan** — the bar shows a short plan (1 line per step, updated as it goes).
4. **Act** — Focus Halo breathes on each target, then the action runs. Progress Ribbon advances.
5. **Verify** — Juvo takes a fresh frame and confirms the expected change.
6. **Summarize** — one-line result in the bar (and spoken, if TTS is on). Offer "Save as Skill" when eligible.

---

## 5. Architecture

### 5.1 Stack

- **App shell:** Tauri 2.
- **Core:** Rust (Cargo workspace).
- **UI:** TypeScript (Juvo Bar, overlays, settings, onboarding, audit log viewer), built with pnpm.
- **Local inference:** llama.cpp (vision-language and text models, GGUF), Whisper-class speech-to-text, open-source wake word engine, optional local TTS.

### 5.2 Rust modules

```
core/
  wake/      wake word detection + push-to-talk hotkey
  ears/      local speech-to-text (English + Hindi), VAD, streaming partials
  eyes/      changed-frame screen capture; accessibility tree → numbered elements
  brain/     instant-intent grammar; skill matcher; planner (local VLM via llama.cpp); verifier
  hands/     action executor: accessibility actions first, raw input fallback
  guard/     safety policy: mode gating, confirmations, stop, pause-on-user-input, redaction
  skills/    learned task recipes: store, match, replay, import/export
  voice/     optional local text-to-speech
  platform/  traits + macos/ and windows/ implementations (+ FakePlatform for tests)
  settings/  config file + OS keychain for secrets
  audit/     local, user-viewable, deletable action log
```

### 5.3 Platform layer

All OS access goes through traits in `platform/`. Nothing above `platform/` calls OS APIs directly.

| Trait               | Responsibility                                                     | macOS                    | Windows                                                         |
| ------------------- | ------------------------------------------------------------------ | ------------------------ | --------------------------------------------------------------- |
| `ScreenSource`      | Frames of a display or single window, change detection             | ScreenCaptureKit         | Windows.Graphics.Capture                                        |
| `AccessibilityTree` | Snapshot of UI elements: role, name, value, bounds, state, actions | AXUIElement              | UI Automation                                                   |
| `ElementActions`    | Press, focus, set value, select, scroll into view, expand          | AX actions               | UIA patterns (Invoke, Value, Selection, Scroll, ExpandCollapse) |
| `RawInput`          | Mouse move/click/scroll, key events, text                          | CGEvent                  | SendInput                                                       |
| `UserInputMonitor`  | Detect real user mouse/keyboard activity                           | CGEventTap (listen-only) | Low-level hooks (listen-only)                                   |
| `AppControl`        | Launch/focus apps, list windows                                    | NSWorkspace              | Shell / Win32                                                   |
| `Overlay`           | Click-through transparent overlay windows                          | NSWindow level           | Layered topmost window                                          |
| `SecretStore`       | Read/write secrets                                                 | Keychain                 | Credential Manager                                              |
| `GlobalHotkey`      | One system-wide key, press and release                             | RegisterEventHotKey      | RegisterHotKey                                                  |
| `Microphone`        | 16 kHz mono audio from the default microphone, in memory           | CoreAudio                | WASAPI                                                          |

`FakePlatform` implements every trait in memory with scripted screens and trees, records every action, and is the only platform used in tests.

### 5.4 Eyes: what Juvo sees

- **Changed-frame capture:** frames are captured on demand and when the screen changes; unchanged frames are skipped. Frames are downscaled for the model and kept in memory only.
- **Numbered elements:** the accessibility tree of the focused window (or chosen window) is flattened into a compact list of visible, actionable elements, each with a short numeric ID valid for one snapshot:

  ```
  [12] button "Send" (enabled)
  [13] textfield "Subject" value="Q3 numbers"
  [14] link "Attach file"
  ```

- Password fields and fields marked secure are listed with role only (`[15] secure_field`) and their values are **never** read.
- Optional set-of-marks: element IDs can be drawn onto the downscaled frame for the vision model.

### 5.5 Brain: how Juvo decides

```
request
  ├─▶ instant intents (grammar, no model, <50 ms) ──────────────▶ guard → hands
  ├─▶ skill match (intent phrases, confidence threshold) ─────────▶ replay (per-step fallback to planner)
  └─▶ planner (local VLM)
         input: request, numbered elements, frame, recent history
         output: stream of Juvo actions (JSON, one per line)
            └─▶ each action: validate → guard → hands as soon as it arrives
                  └─▶ verify with fresh frame ─ mismatch? ─▶ re-plan from current state
```

#### 5.5.1 Instant intents

A small, deterministic grammar (English + Hindi phrasings) for common commands that need no model: open/quit/switch app, volume/mute, brightness, screenshot, lock screen, media play/pause/next, new tab/window, scroll up/down, "stop", "undo that" (where supported), mode switches. Target: recognized and dispatched in **<50 ms** from final transcript.

#### 5.5.2 Juvo action format

The planner emits Juvo's own JSON action objects, one per line, so each can be executed as soon as it is complete and validated.

```json
{"act":"click","target":{"id":14},"why":"open attach dialog"}
{"act":"type","target":{"id":13},"text":"Q3 numbers"}
{"act":"key","keys":["ctrl","s"]}
{"act":"scroll","target":{"id":7},"direction":"down","amount":3}
{"act":"open","app":"Calculator"}
{"act":"quit","app":"Calculator"}
{"act":"wait","until":{"element":"button \"Done\""},"timeout_ms":5000}
{"act":"say","text":"I couldn't find an invoice from March."}
{"act":"done","summary":"Replied to Priya with invoice_0412.pdf attached."}
```

Rules:

- `target` is an element ID from the current snapshot. Coordinates (`{"x":..,"y":..}`) are accepted only as a fallback when no element matches, and only in Autopilot mode.
- `key` uses platform-neutral names; `ctrl` maps to `cmd` on macOS where the shortcut convention requires it (handled by `hands/`, not the model).
- Unknown fields are rejected; malformed lines trigger one repair attempt, then a re-plan.
- Every action carries a short `why` shown in the bar (optional for `say`/`done`).
- `quit` asks a running app to quit the way its own Quit command does (it may ask to save; nothing is forced). It comes from the user's own words ("quit Chrome", "close the calculator", "Chrome बंद करो") or a Skill; the planner is not offered it yet. "Close" followed by something on screen ("close window", "close this") is not an app and goes to the planner.
- Hard limits: max steps per task (default 40), max re-plans (default 5), overall timeout (default 5 min). On limit, Juvo stops and explains.

#### 5.5.3 Verify loop

After each action (or batch of quick actions), Juvo captures a fresh frame + tree and checks the expected effect (element appeared/disappeared, value changed, window changed). On mismatch it re-plans from the current state instead of continuing blindly.

### 5.6 Hands: how Juvo acts

1. Prefer accessibility actions (press, set value, focus, select).
2. If the element supports no suitable action and mode is Autopilot, use raw input at the element's center.
3. If mode is Assist and only raw input would work, ask the user to allow it once or switch to Autopilot.
4. Typing via set-value when supported; otherwise synthetic keystrokes (Autopilot).
5. Every action passes through `guard/` first. `hands/` refuses any action without a guard approval token.

### 5.7 Local models

- **Hardware tiers** auto-detected at first run and on settings open:

  | Tier   | Detection                             | Default stack                                                  |
  | ------ | ------------------------------------- | -------------------------------------------------------------- |
  | **T1** | 8 GB RAM, no capable GPU              | Small VLM, quantized; instant intents + Skills carry more load |
  | **T2** | 16 GB RAM or Apple silicon 16 GB      | Mid VLM                                                        |
  | **T3** | 32 GB+ RAM or discrete GPU ≥8 GB VRAM | Largest supported VLM                                          |

- **Model choice is benchmark-driven.** The default model for each tier is chosen by running the suite in `bench/` (task success, first-action latency, tokens/s, memory) and recorded in a versioned manifest. Models are never hard-coded from memory.
- **Download manager:** resumable downloads, SHA-256 verification against the manifest, disk-space check, clear progress UI, delete/redownload in settings. Model files live in the app data folder.
- Models load lazily and unload after an idle period to meet idle RAM targets.

### 5.8 Other models the user has (optional)

- **Local servers:** Ollama, LM Studio, and any server that speaks OpenAI's chat format (Jan, llama.cpp, KoboldCpp, GPT4All, LocalAI, vLLM, Docker Model Runner). Juvo finds the running ones when the user opens the model settings.
- **Cloud services with the user's own API key:** Anthropic, OpenAI, Google Gemini, and OpenAI-compatible addresses.
- **Never on by itself.** A provider is used only after the user picks it, at first run or in Setup, with a clear explanation of what is sent (frames, element lists, request text). Anything that leaves the computer also needs the master "allow cloud" switch, including servers on the local network and cloud models reached through a local program (such as Ollama's `:cloud` models).
- API keys stored only in the OS keychain; never in config files or logs. A key belongs to one server address and is never sent to another.
- The Juvo Bar shows the destination for every request (e.g., "→ Anthropic", "→ Ollama on this device"). Juvo never switches provider by itself: if the chosen one fails, it says so.
- Per-provider policy: "never send screenshots" (element list only) option.
- Plain `http` is accepted only for this computer and the local network. Redirects are not followed.
- **The user's ChatGPT plan**, through OpenAI's official "Sign in with ChatGPT": the user approves Juvo on OpenAI's page in their own browser, and can limit or disconnect it in ChatGPT's settings. No API key. The renewable token lives in the keychain, the one-hour token only in memory.
- **The user's ChatGPT plan through the Codex app**, for people who already use OpenAI's Codex on their computer: Juvo starts the user's own Codex (`codex app-server`) and asks it to plan. Codex runs its own sign-in in the user's browser and keeps and renews its tokens itself; Juvo never reads them. Every turn is read-only, Codex is never given approvals, and any command or file change it proposes is declined. OpenAI tolerates this for local, open-source apps but recommends "Sign in with ChatGPT", so Setup offers that first and says so.
- **Not used:** the sign-ins of other apps and command-line tools (Claude, ChatGPT, Gemini). Juvo never reads their tokens or cookies. Claude and Gemini need an API key, because their terms do not let other apps use a plan.

### 5.9 Voice

- **Ears from an account (optional):** instead of the local model, a connected OpenAI key or OpenRouter can turn speech into text. The recording is sent once, after the user has finished speaking, never while they speak; it needs the cloud switch; "Hey Juvo" is still detected on the device. An account that can hear becomes the voice when it is first chosen and no speech model is installed, so nothing has to be downloaded to start talking. A ChatGPT plan and Claude cannot take sound.
- **Ears:** local Whisper-class STT, English (US/UK/Canadian/Indian accents) and Hindi, with voice activity detection and streaming partial transcripts. Code-mixed Hindi-English supported best-effort.
- **The computer's own ears:** on macOS, Apple's speech recogniser with on-device recognition forced on, so nothing is downloaded and the recording never leaves the Mac; a language the Mac cannot do on device is not offered (on a 16 GB M1: English yes, Hindi no). The user can choose it in Setup, and it hears by itself while Juvo's own speech model is not installed. It needs macOS's Speech Recognition permission, asked the first time it is used. Windows has no recogniser Juvo can use this way (the modern one cannot take a recording and sends dictation to Microsoft; the older one is English-only and weak), so there Juvo's model or an account hears.
- **Wake:** "Hey Juvo" via an open-source wake word engine with a custom-trained model; sensitivity slider; off switch.
- **Voice (TTS):** optional spoken results and questions, in the system's own voice on the device (nothing downloaded, nothing sent). Off by default. Juvo goes quiet when the user starts to talk, on stop, and when the user takes over. Everything spoken is also written in the bar.
- Audio is processed in memory and discarded. It is never written to disk or logged.

---

## 6. Safety and privacy

### 6.1 Stopping and pausing

- **Esc pressed twice** within 600 ms, or saying **"Juvo, stop"**, halts all activity immediately, cancels the plan and releases any held keys/buttons.
- **Any real user mouse or keyboard input** pauses Juvo. The bar shows "Paused — you took over" with Resume / Cancel.
- Stop is handled at the highest priority, outside the planner, and must work even if the model is busy.

### 6.2 Confirmation

When Juvo itself chose the action (a planner step, or a step of a saved Skill), a **confirm card** appears before any action that:

- sends a message or email, posts, or shares;
- deletes, overwrites or empties anything;
- pays, purchases, or submits payment details;
- submits personal data in a form;
- enters credentials or signs in;
- quits an app or closes a window or tab;
- types text containing a line break (each line break presses Return);
- targets an element whose own label is a risky word (Send, Delete, Pay, Submit, Buy…).

Held modifier keys are folded into later keys when judging risk, so "hold Ctrl" then "type w" counts as Ctrl+W. Typing dangerous shell commands (for example recursive deletes or piping a download into a shell) is denied outright. When the guard cannot decide, it denies.

When the user's own words name the action ("close tab", "press cmd+w", "quit Spotify"), it runs at once: asking again adds nothing. Typing into a password field, and raw input in Assist mode, still ask.

The card shows exactly what will happen ("Send email to priya@… with 1 attachment"), with the keys as they will really be pressed on this computer. **There is no countdown**: the card waits for an answer. Confirm by click, Enter, or saying "yes"/"haan"; Cancel, Esc, "no"/"nahi" or Stop mean no.

### 6.3 Data boundaries

- **Password fields are never read**, captured into model input, or logged. Secure fields are masked in frames sent to any model.
- **Private Window mode:** the user picks one app; Juvo sees and acts only in that app's windows. Everything else is excluded from capture and trees.
- **Where-data-goes indicator:** the bar always shows "On this device" or the cloud destination.
- **Audit log:** a local log of actions (time, app, action type, target role/name, result) — never screen content, typed text or audio. Viewable, filterable, exportable and deletable in the app. Retention default 30 days.
- **No telemetry** by default. Optional, opt-in crash reports with no screen, text or audio content.
- Secrets live only in the OS keychain.

### 6.4 Guard policy (summary)

`guard/` receives every proposed action with context and returns `allow`, `confirm(reason)`, or `deny(reason)`. It enforces: current mode, Private Window scope, sensitive-action confirmations, secure-field rules, step/time limits, and pause/stop state. Guard rules are unit-tested exhaustively and cannot be bypassed by the planner.

---

## 7. Skills

- After a successful multi-step task, the bar offers **"Save as Skill"**.
- A Skill stores: name, intent phrases (user can add more), parameters (e.g., `{recipient}`), and steps as **UI selectors** — app, window, role, name, relative path in the tree — never pixel positions.
- **Replay** runs steps directly without the planner, each still through guard and verify. If a step's selector fails, Juvo falls back to the planner for that step only and offers to update the Skill.
- Skills list in settings: rename, edit phrases, delete, run.
- **Import/export** as JSON (Juvo's own schema, versioned). Imported Skills are shown step-by-step for review before first run.

---

## 8. Visual identity and UI

### 8.1 Palette

| Name  | Hex       | Use                                              |
| ----- | --------- | ------------------------------------------------ |
| Sky   | `#3EB6FF` | Brand accent, Focus Halo, ribbon, primary button |
| Azure | `#0B7FD1` | Accent on white (links, the dot on light)        |
| Night | `#0B1220` | Primary dark surface, text on light              |
| Slate | `#141E30` | Raised dark surfaces (the Juvo Bar)              |
| Mist  | `#EAF4FB` | Light tinted surfaces                            |
| White | `#FFFFFF` | Text on dark, light surfaces                     |

**Light, over a living scene.** Juvo is a light app whatever the system's theme: there is no dark mode. Behind everything in its window is a beach: the sun with its light on the water, clouds and gulls, three lines of waves, a sailboat and someone on a paddle board, coconut palms, and a lounger under a sky-blue umbrella on the sand; the mascot floats above the water. It is always a sunset, never dark: a blue sky that warms to pink, orange and gold only near the horizon, where the sun is setting into the sea. It is a still picture, so it costs no CPU while Juvo waits. Everything the user reads or presses sits on clear frosted glass above it: a thin white fill with the scene blurred behind it, a light edge and a sheen. Text is Night `#0B1220`, and softer text is dark enough to read wherever the sunset is behind the glass. The scene is decoration only: hidden from screen readers and never in the way of a click. Panels and controls are flat; only the scene and the mascot blend colours. The sunset's colours (pink, orange, gold, sand) are used only in the scene. Text in the accent colour uses Azure, because Sky on white is too faint to read.

Typography (the owner's choice): **Great Vibes**, a flowing script, only for the name "Juvo"; **Josefin Sans** for headings; **Jost** for everything the user reads; **IBM Plex Mono** for plans, element IDs and logs. All bundled. None of them has Devanagari, so Hindi uses the system's own Devanagari font (Kohinoor Devanagari on macOS, Nirmala UI on Windows).

### 8.2 Signature elements

- **Juvo Bar** — a frosted-glass bar that slides down from the top center of the screen. States: listening (live waveform + transcript), thinking, plan (steps with current step highlighted), progress, paused, confirm, summary. Shows mode and where-data-goes at all times. Draggable; remembers position.
- **Spark** — Juvo's own pointer: the glowing dot of the mascot's curl. While Juvo runs it rests just below and to the right of the user's mouse pointer and rides along with it (Settings → Display, on by default). macOS gives no app a public way to replace the system pointer in other apps, so Juvo keeps it company instead. It flies to whatever Juvo is about to use, comes back when the task is over, and shows by its shape whether Juvo is listening, thinking, working, asking, paused, done or stuck. The pointer's place is read only to draw it: never kept, sent or logged. It is left out of Juvo's own screen captures.
- **Focus Halo** — a 2 px Sky glowing outline around the target element that **breathes once** (≈300 ms) right before each action.
- **Progress Ribbon** — a 3 px Sky line along the top edge of the screen, filling as steps complete.
- **Teach overlays** — arrows, numbered badges and short captions in brand colors, drawn on a click-through overlay.
- **Confirm card** — anchored under the bar, countdown ring, clear primary "Do it" and default "Cancel".

### 8.3 Motion and accessibility

- Respect OS reduce-motion: halo shows without breathing, bar appears without sliding, ribbon steps instead of animating.
- All UI keyboard-navigable and screen-reader labeled; WCAG 2.2 AA contrast.
- Overlays are click-through and excluded from Juvo's own capture.

### 8.4 Other screens

- **Onboarding:** welcome → who does the thinking (this computer, or the user's account) → permissions (with live check) → model download for what was chosen → mic + wake word test → mode explanation → try a first command.
- **Settings:** general (hotkey, wake word, language), modes & safety, models (local/cloud), privacy (Private Window, audit retention, telemetry), Skills, about.
- **Audit log viewer:** searchable table, filters by date/app/result, export, delete all.

---

## 9. Performance targets

| Metric                                               | Target                          |
| ---------------------------------------------------- | ------------------------------- |
| Instant intent, final transcript → action dispatched | **< 50 ms**                     |
| First planner action on a 16 GB machine              | **< 1.5 s** from end of request |
| Idle CPU (wake word on)                              | **< 2 %**                       |
| Idle RAM (models unloaded)                           | **< 300 MB**                    |
| Stop latency (Esc Esc / "Juvo, stop")                | < 100 ms to halt input          |
| Focus Halo pre-action pause                          | ≈ 300 ms (0 with reduce-motion) |

Targets are measured by the `bench/` suite and tracked per release on reference machines for both OSes.

---

## 10. Settings and storage

- Config: a versioned TOML/JSON file in the OS app-data folder; migrations on upgrade.
- Secrets: OS keychain only (Keychain / Credential Manager).
- Models: app-data `models/` with manifest.
- Skills: app-data `skills/` as JSON.
- Audit log: app-data `audit/`, local only.

---

## 11. Release and distribution

- macOS: Developer ID signed, notarized, stapled `.dmg`; auto-update via signed update feed.
- Windows: signed MSIX (Store-ready) and signed MSI; auto-update for MSI.
- Release notes and user docs per version. Localized UI strings in English (en-US, en-GB, en-CA, en-IN) and Hindi.

---

## 12. Success criteria for v1

- ≥ 80 % success on the `bench/` task suite on T2 hardware, local models only.
- All performance targets met on reference machines.
- Zero guard-bypass bugs open; zero logging of screen/text/audio content in audit.
- Full feature parity between macOS and Windows.

---

## 13. Glossary

- **Instant intent** — a command handled by a fixed grammar with no model call.
- **Planner** — the local (or optional cloud) model that turns a request + screen into Juvo actions.
- **Numbered element** — an accessibility element with a short ID valid for one snapshot.
- **Skill** — a saved, replayable recipe of UI-selector steps with intent phrases.
- **Guard** — the safety layer every action passes through.
- **FakePlatform** — in-memory test double for all platform traits.
