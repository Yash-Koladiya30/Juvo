# Testing Juvo

## Automated checks

Run before every commit (CI runs the same on macOS and Windows):

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
pnpm lint && pnpm typecheck && pnpm test
```

Automated tests never touch the real mouse, keyboard, screen or keychain. They use
`juvo_core::platform::fake::FakePlatform` (feature `fake`, always on in unit tests).

## Manual smoke checks

These touch the real OS and are `#[ignore]`d. Run them by hand on a developer machine
(macOS and Windows) when the code they cover changes.

### Keychain (`platform::keychain`)

```sh
cargo test -p juvo-core keychain_smoke -- --ignored
```

Writes, overwrites, reads and deletes `smoke.test_key` under the service
`app.juvo.desktop.smoke-test`, then checks it is gone. Expected: `1 passed`.
On macOS the first run may show a Keychain access prompt; choose "Always Allow".
Afterwards, Keychain Access (macOS) or Credential Manager (Windows) should show no
leftover `app.juvo.desktop.smoke-test` entry.

| Date       | OS                 | Result |
| ---------- | ------------------ | ------ |
| 2026-12-17 | macOS 26.6 (arm64) | passed |

### macOS screen capture (`platform::macos::capture`)

Grant Screen Recording to the terminal or IDE first, then:

```sh
cargo test -p juvo-core mac_capture_smoke -- --ignored --nocapture
```

Captures the primary display once and prints only its size and capture time.
Expected: `captured WxH in …` and `1 passed`.

### Microphone (`platform::os_microphone`)

Allow the microphone for the terminal or IDE when asked, then:

```sh
cargo test -p juvo-core microphone_smoke -- --ignored --nocapture
```

Listens for one second in memory and prints only the number of samples and how loud it was.
Expected: about 16,000 samples and a level above 0.00 (exactly 0.00 means the OS is
delivering silence because permission is missing).

### Push-to-talk in the app

`pnpm tauri dev`, switch to another app, then:

- Tap Ctrl+Space: the Juvo window comes to the front.
- Hold it and speak: the other app keeps the focus, Juvo shows "Listening…" and the meter
  moves. On release it shows how long it heard you.
- Hold it and press Esc in the Juvo window: "Cancelled."

### macOS reserved shortcuts (`platform::macos::shortcuts`)

```sh
cargo test -p juvo-core mac_shortcuts_smoke -- --ignored --nocapture
```

Expected: Cmd+Space is taken while Spotlight uses it. Ctrl+Space is taken only when
"Select the previous input source" is switched on in Keyboard Shortcuts.

## Looking at the running app from screenshots

Juvo leaves its own windows (the bar, the overlay with the Spark and the Focus Halo) out of
screen captures, so it never reads itself. To check them from screenshots, start a development
build with:

```sh
JUVO_SHOW_IN_CAPTURE=1 pnpm tauri dev
```

Release builds ignore the variable. Capturing another app's windows needs Screen Recording
permission for the terminal or IDE taking the screenshot.

To check the running app by hand from a terminal or IDE that has Accessibility permission,
`tools/handtest` has two helpers (build `ui` with the command at the top of `ui.swift`):
`ui` lists Juvo's windows and elements, presses a button by its label and says who has the
keyboard; `say.sh` types a request only when Juvo is in front and its own field has the
keyboard, so keystrokes never land in another app or a password dialog. They are for checking
by hand with the owner's permission, never for automated tests.

Without a signing certificate every rebuild of a development build is a new program to
macOS, so the first keychain read after it asks for the login keychain password again. Only
the person at the Mac answers it; never type it from a script.

To stop that, give the Mac a free, self-signed development certificate (no Apple account
needed, once per Mac):

1. `tools/dev-sign/make-cert.sh` makes "Juvo Development" in the login keychain. The private
   key never leaves the keychain.
2. Add the runner to the local, untracked `.cargo/config.toml` (use this checkout's path):

   ```toml
   [target.'cfg(target_os = "macos")']
   runner = ["/path/to/Juvo/tools/dev-sign/run.sh"]
   ```

`run.sh` signs `juvo-app` with that certificate before `cargo run` (and so `pnpm tauri dev`)
starts it; other programs, and Macs without the certificate, run as before. The first signing
asks once for the login keychain password ("codesign wants to access key"): choose "Always
Allow". The first keychain read by the newly signed app asks once more; "Always Allow" there
lasts across rebuilds.

### Test builds for other people

`tools/release/build-mac.sh` builds `Juvo.app` and `Juvo-<version>-<arch>.dmg` (under
`release/bundle/` in the build folder). On a Mac that has "Juvo Development" it signs the app
with it, with the hardened runtime and the microphone entitlement in
`src-tauri/Entitlements.plist`, so a tester who installs a new version keeps the permissions
they gave and their keychain "Always Allow". Without the certificate it signs ad hoc and says
so. Neither is notarized: on the tester's Mac each newly downloaded version needs System
Settings → Privacy & Security → Open Anyway at its first start. Only a Developer ID removes that.

Sign every release with this same certificate: a new one is a different app to macOS, and
testers grant everything again. Its private key exists only in this Mac's login keychain, so
back it up once (Keychain Access → My Certificates → "Juvo Development" → Export, a
password-protected `.p12` kept somewhere safe, never in the repo) and import that on any other
Mac that builds releases.

### Publishing a release

The README's download links point at the newest release, so both files go up together:

1. Set the new version in `src-tauri/tauri.conf.json` (and `Cargo.toml`, `package.json`), commit
   and push.
2. Build the Windows installer on GitHub. The run also installs it and checks that Juvo starts;
   its `started` artifact is a picture of that screen.
   ```sh
   gh workflow run windows-installer.yml --ref main
   gh run watch
   gh run download <run id> -n windows-installer -D <folder>
   ```
3. On the Mac with the "Juvo Development" certificate:
   `tools/release/publish-mac.sh <folder>/Juvo-windows-x64-setup.exe`

The installer is not signed, so SmartScreen warns about it.

## Windows compile check without CI

```sh
rustup target add x86_64-pc-windows-msvc
cargo clippy -p juvo-core --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

### Windows screen capture (`platform::windows::capture`)

On a Windows 10 1903+ machine:

```sh
cargo test -p juvo-core win_capture_smoke -- --ignored --nocapture
```

Expected: `captured WxH in …` matching the primary monitor's physical resolution.

### macOS accessibility tree (`platform::macos::ax`)

Grant Accessibility to the terminal or IDE, focus any app window, then:

```sh
cargo test -p juvo-core mac_ax_smoke -- --ignored --nocapture
```

Prints only the node count and time taken.

### Windows accessibility tree (`platform::windows::uia`)

Focus any window, then:

```sh
cargo test -p juvo-core win_uia_smoke -- --ignored --nocapture
```

Prints only the node count and time taken.

## Fixture app

`pnpm tauri dev -- -- --fixture` opens the Juvo Fixture window (name, password pre-filled
with `fixture-secret-7Q9`, Save, Delete account with a confirm dialog, a list). Use it for
manual real-OS checks of capture, accessibility trees and input. Automated end-to-end tests
use the scripted model `platform::fake::fixture` instead (`crates/juvo-core/src/e2e_tests.rs`).

### Local model (`juvo-llm`)

Needs cmake (`brew install cmake` on macOS). Download any small instruct GGUF, then:

```sh
JUVO_TEST_MODEL=/path/to/model.gguf cargo test -p juvo-llm local_model_smoke -- --ignored --nocapture
```

Checks free text, a grammar-constrained answer, early stop and context overflow, and prints
time to first token and tokens per second.

### Apps and windows (`platform::OsApps`)

Read-only (lists running apps and windows, changes nothing):

```sh
cargo test -p juvo-core mac_apps_smoke -- --ignored --nocapture   # macOS
cargo test -p juvo-core win_apps_smoke -- --ignored --nocapture   # Windows
```

Opening and switching apps brings windows to the front, so it has no automated test. Try it
in the running app: say or type "open Calculator", then "open Calculator" again (it should
switch to the running one, not start a second).

### Speech-to-text (`juvo-speech`)

```sh
cargo run --release -p juvo-bench -- download whisper-small-int8
JUVO_TEST_SPEECH_MODEL=bench/models/whisper-small-int8 \
  cargo test -p juvo-speech local_stt_smoke -- --ignored --nocapture
```

Checks that silence gives no text and that a sentence spoken by the macOS `say` command is
heard. To try it with your own voice in the app:

```sh
JUVO_MODELS_DIR="$PWD/bench/models" pnpm tauri dev
```

Hold Ctrl+Space and speak: words appear while you talk, and "You said: …" when you let go.

### Wake word (`juvo-speech`, `juvo_core::wake`)

```sh
cargo run --release -p juvo-bench -- download kws-zipformer-gigaspeech-3.3m
export JUVO_TEST_WAKE_MODEL="$PWD/bench/models/kws-zipformer-gigaspeech-3.3m"
cargo test --release -p juvo-speech wake_smoke -- --ignored --nocapture   # hears "Hey Juvo", no false wakes
cargo test --release -p juvo-speech wake_cost -- --ignored --nocapture    # share of one core it needs
```

Both use the macOS `say` voices. With your own voice: start the app as in the speech section,
allow the microphone by holding Ctrl+Space once, restart, then say "Hey Juvo" followed by a
request. The window should show "Listening…" and then what you said, without "Hey Juvo".
