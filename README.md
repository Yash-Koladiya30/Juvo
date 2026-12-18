<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/hero-dark.svg">
    <img src="assets/readme/hero-light.svg" width="100%" alt="Juvo. Say it. Juvo does it. Runs your Mac or Windows PC by voice. Private by choice.">
  </picture>
</p>

<p align="center">
  <b>Juvo</b> (Latin <i>iuvo</i>, "I help") listens to a request, looks at the screen,<br>
  plans the steps and carries them out, the way a person would.
</p>

<p align="center">
  <a href="#try-it">Try it</a> ·
  <a href="#you-choose-who-does-the-thinking">Your choice</a> ·
  <a href="#you-stay-in-charge">Safety</a> ·
  <a href="#where-it-stands">Status</a> ·
  <a href="docs/SPEC.md">Spec</a>
</p>

> [!WARNING]
> Juvo is in development. There is no release yet, and it has not been tried on a real Windows machine.
> See [Where it stands](#where-it-stands).

## Say it

| You say                                                 | Juvo                                                   |
| ------------------------------------------------------- | ------------------------------------------------------ |
| "Mute." · "Volume to 30." · "Open Spotify."             | Does it at once. No model is asked.                    |
| "Open Settings and turn on dark mode."                  | Plans the steps, shows them, does them, checks them.   |
| "Copy the totals from this sheet into an email to Sam." | Does the work, then **asks before sending**.           |
| "Show me how to add a page number in Word."             | Points at each step and lets you do it (Teach mode).   |
| "स्क्रीनशॉट लो"                                           | Takes a screenshot. English and Hindi are both spoken. |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/flow-dark.svg">
  <img src="assets/readme/flow-light.svg" width="100%" alt="How a request runs: 1 Listen, by voice or typing. 2 Understand, instantly or with a plan. 3 Plan, in steps you can read. 4 Act, with one halo per step. 5 Verify, by looking again. 6 Report, in one line.">
</picture>

## You choose who does the thinking

Juvo asks once, on first start. There is no hidden default, and Juvo has no servers of its own.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/choice-dark.svg">
  <img src="assets/readme/choice-light.svg" width="100%" alt="Start fast: use your own account, a ChatGPT plan, OpenRouter or an API key. Ready in about two minutes; screen content goes to that company. Keep it private: run on this computer. Free, offline, no account, one 2.7 GB download; nothing leaves this computer.">
</picture>

| Way                         | How you connect                              | Who pays     |
| --------------------------- | -------------------------------------------- | ------------ |
| This computer               | One download                                 | Nobody       |
| ChatGPT plan                | Sign in on OpenAI's page                     | Your plan    |
| OpenRouter                  | Sign in on OpenRouter's page                 | Your credits |
| Claude, OpenAI, Gemini      | Your API key, kept in the system keychain    | Your key     |
| Ollama, LM Studio and alike | Found by itself when running on your machine | Nobody       |

Your voice is turned into text on your computer in every case. The Juvo Bar always shows where a request goes.

## You stay in charge

- **Stop at once.** Press <kbd>Esc</kbd> twice, or say "Juvo, stop".
- **Touch the mouse or keyboard and Juvo pauses.** You decide whether it carries on.
- **It asks first** before sending, deleting, paying, signing in, or closing anything. No answer in 10 seconds means no.
- **Password fields are never read**, and are blacked out in anything a model sees.
- **A local activity log** records what Juvo did, never what was on the screen, typed or said. You can read, export and delete it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/modes-dark.svg">
  <img src="assets/readme/modes-light.svg" width="100%" alt="Four modes. Preview shows each target and changes nothing. Assist, the default, acts through the app and leaves your pointer alone. Autopilot, opt-in, uses the real mouse and keys when nothing else works. Teach points and explains while you do the clicking.">
</picture>

## Try it

There is no installer to download yet. Build it from source:

```sh
# Needs Rust (stable), Node 24, pnpm 10 and cmake.
git clone https://github.com/Yash-Koladiya30/Juvo.git
cd Juvo
pnpm install
pnpm tauri dev
```

Hold <kbd>Ctrl</kbd>+<kbd>Space</kbd> and speak, or type. Start in **Preview** mode: it shows what it would do and changes nothing.

On macOS, Juvo asks for Microphone, Accessibility, Input Monitoring and Screen Recording. The Setup tab shows which are still missing.

To build the app bundle: `pnpm tauri build --bundles app`. It is not notarized, so macOS asks you to allow it under Privacy & Security.

## Where it stands

| Part                                                         | State                                               |
| ------------------------------------------------------------ | --------------------------------------------------- |
| Seeing the screen, acting, the safety guard                  | Built and tested                                    |
| Planning on the computer                                     | Built; 21 of 22 test tasks on a 16 GB Mac           |
| Push-to-talk, speech-to-text, "Hey Juvo"                     | Built; Hindi and Indian-English accents weak        |
| Your own account (ChatGPT, OpenRouter, API key, local tools) | Built; not yet tried against the real services      |
| The app on a real Mac screen                                 | Not yet tried end to end                            |
| Windows                                                      | Compiles and passes tests in CI; never run for real |
| Skills, spoken replies, signed installers, auto-update       | Not built yet                                       |

The full list is in [docs/PLAN.md](docs/PLAN.md).

## For developers

Tauri 2 shell, a Rust core, a TypeScript UI. Local models run on llama.cpp and sherpa-onnx.

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
pnpm lint && pnpm typecheck && pnpm test
```

Tests never touch the real mouse or keyboard: they run on an in-memory platform.

- [docs/SPEC.md](docs/SPEC.md): what Juvo is and how it is built
- [docs/PLAN.md](docs/PLAN.md): tasks, decisions and the work log
- [docs/HANDOFF.md](docs/HANDOFF.md): setting up a machine
- [docs/TESTING.md](docs/TESTING.md): checks to run by hand
- [bench/README.md](bench/README.md): how models are measured and chosen

## The character

<img src="assets/mascot/juvo-face-turnaround.png" width="100%" alt="Juvo's mascot from the front, three-quarter, side, back and top: a glossy sky-blue sprite with a white face, big dark eyes, fin ears and a curl ending in a glowing dot.">

The dot on its curl lights up when Juvo listens. Masters, including a 3D model, are in [assets/mascot](assets/mascot).

## Licence

[MIT](LICENSE). Free and open source.
