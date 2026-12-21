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
  <a href="https://github.com/Yash-Koladiya30/Juvo/releases/latest/download/Juvo-mac-apple-silicon.dmg"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/button-mac-dark.svg"><img src="assets/readme/button-mac-light.svg" width="300" alt="Download Juvo for Mac"></picture></a>&nbsp;&nbsp;
  <a href="https://github.com/Yash-Koladiya30/Juvo/releases/latest/download/Juvo-windows-x64-setup.exe"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/button-windows-dark.svg"><img src="assets/readme/button-windows-light.svg" width="300" alt="Download Juvo for Windows"></picture></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/licence-MIT-3EB6FF" alt="Licence: MIT">
  <img src="https://img.shields.io/badge/macOS-13%2B-0B7FD1" alt="macOS 13 or later">
  <img src="https://img.shields.io/badge/Windows-10%20%C2%B7%2011-0B7FD1" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/speaks-English%20%C2%B7%20%E0%A4%B9%E0%A4%BF%E0%A4%A8%E0%A5%8D%E0%A4%A6%E0%A5%80-0B1220" alt="Speaks English and Hindi">
  <img src="https://img.shields.io/badge/runs-on%20your%20computer-0B1220" alt="Runs on your computer">
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#set-up-in-five-steps">Set up</a> ·
  <a href="#ask-juvo">Ask</a> ·
  <a href="#the-spark-juvos-pointer">The Spark</a> ·
  <a href="#you-stay-in-charge">Safety</a> ·
  <a href="#skills">Skills</a>
</p>

<p align="center"><img src="assets/readme/shots/working.jpg" width="820" alt="Juvo at work on a Mac: its bar at the top of the screen lists the steps, and a blue halo with Juvo's pointer marks the Search button it is about to press on Wikipedia."></p>

## What you can say

| You say                                                 | Juvo                                                   |
| ------------------------------------------------------- | ------------------------------------------------------ |
| "Mute." · "Volume to 30." · "Open Spotify."             | Does it at once. No model is asked.                    |
| "Quit Chrome." · "Close the calculator."                | Asks the app to quit, the way its own Quit does.       |
| "Open Settings and turn on dark mode."                  | Plans the steps, shows them, does them, checks them.   |
| "Copy the totals from this sheet into an email to Sam." | Does the work, then **asks before sending**.           |
| "Show me how to add a page number in Word."             | Points at each step and lets you do it (Teach mode).   |
| "Remember that my manager is Sam."                      | Keeps it as a note for later requests.                 |
| "स्क्रीनशॉट लो"                                           | Takes a screenshot. English and Hindi are both spoken. |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/flow-dark.svg">
  <img src="assets/readme/flow-light.svg" width="100%" alt="How a request runs: 1 Listen, by voice or typing. 2 Understand, instantly or with a plan. 3 Plan, in steps you can read. 4 Act, with one halo per step. 5 Verify, by looking again. 6 Report, in one line.">
</picture>

## Download

Free and open source. Pick your computer:

<p align="center">
  <a href="https://github.com/Yash-Koladiya30/Juvo/releases/latest/download/Juvo-mac-apple-silicon.dmg"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-mac-dark.svg"><img src="assets/readme/download-mac-light.svg" width="390" alt="Download Juvo for Mac (.dmg). Needs Apple silicon, M1 or later, and macOS 13 or later."></picture></a>&nbsp;&nbsp;
  <a href="https://github.com/Yash-Koladiya30/Juvo/releases/latest/download/Juvo-windows-x64-setup.exe"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/download-windows-dark.svg"><img src="assets/readme/download-windows-light.svg" width="390" alt="Download Juvo for Windows (.exe). Needs Windows 10 or 11, 64-bit."></picture></a>
</p>

- **Mac:** open the `.dmg` and drag Juvo to Applications. Then [open it the first time](#opening-juvo-the-first-time-mac).
- **Windows:** open the `.exe` and follow the steps. Juvo is not signed yet, so if Windows says "Windows protected your PC", press **More info**, then **Run anyway**.

Older versions are on the [releases page](https://github.com/Yash-Koladiya30/Juvo/releases).

### Opening Juvo the first time (Mac)

Juvo is not notarized by Apple yet, so macOS stops it once. Allow it like this:

1. Open Juvo from Applications. macOS says it was not opened. Press **Done**.
2. Open **System Settings → Privacy & Security** and scroll down to **Security**.
3. Next to "Juvo was blocked to protect your Mac", press **Open Anyway**.
4. In the question that follows, press **Open Anyway** again and confirm with your password or Touch ID.

You do this once. After that Juvo opens like any other app.

### Switching Juvo on in Privacy & Security

Juvo's Setup shows which permissions are missing and has an **Allow** button for each. If macOS does not ask, or you said no earlier, switch them on yourself:

1. Open **System Settings → Privacy & Security**.
2. Open each of these in turn and switch **Juvo** on:
   - **Microphone**
   - **Accessibility**
   - **Input Monitoring**
   - **Screen & System Audio Recording** (called Screen Recording on older macOS)
   - **Speech Recognition**, only if your Mac's own recogniser hears for Juvo
3. If Juvo is not in a list, press **Allow** for that permission in Juvo's Setup first: that puts it there. In Accessibility and Input Monitoring you can also press **+** and choose Juvo from Applications.
4. Back in Juvo, press **Restart Juvo**. Screen Recording and Input Monitoring only work after a restart.

You can switch any of them off again in the same place; Setup then lists it as missing.

## Set up in five steps

Juvo opens on Setup the first time. Each step is one screen, and you can go back to any of them later.

### First, choose who does the thinking

Juvo asks once. There is no hidden default, and Juvo has no servers of its own.

<p align="center"><img src="assets/readme/shots/choice.jpg" width="760" alt="How should Juvo think? Start fast: use your ChatGPT plan, an API key or an AI program you already run. Keep it private: run on this computer with one 2.7 GB download; nothing leaves this computer."></p>

| Way                         | How you connect                              | Who pays     |
| --------------------------- | -------------------------------------------- | ------------ |
| This computer               | One download                                 | Nobody       |
| ChatGPT plan                | Sign in on OpenAI's page                     | Your plan    |
| OpenRouter                  | Sign in on OpenRouter's page                 | Your credits |
| Claude, OpenAI, Gemini      | Your API key, kept in the system keychain    | Your key     |
| Ollama, LM Studio and alike | Found by itself when running on your machine | Nobody       |

### 1. Thinking

Connect an account, or stay on this computer. One line per service; "Use" makes it the one that plans, from your next request on.

<details>
<summary>See the screen</summary>

<p align="center"><img src="assets/readme/shots/thinking.jpg" width="760" alt="Setup step 1, Who does the thinking: this computer, ChatGPT plan, ChatGPT through Codex, Claude, OpenAI, Gemini, OpenRouter, DeepSeek and Ollama, each with its own button."></p>

</details>

### 2. Voice

Choose who turns your speech into text: your Mac's own recogniser (no download), Juvo's speech model (also hears Hindi), or an OpenAI key or OpenRouter. Here you can also have results said out loud, and switch on **Live**.

<p align="center"><img src="assets/readme/shots/voice.jpg" width="760" alt="Setup step 2, Who hears you: this Mac's own speech is in use; Juvo's speech model needs a 360 MB download; switches for spoken results and Live."></p>

### 3. Downloads and permissions

Juvo lists what it still needs and why. Press **Allow** next to a permission, then **Restart Juvo** if it asks. If one stays "Not allowed yet", [switch it on in Privacy & Security](#switching-juvo-on-in-privacy--security).

| Permission         | Why Juvo needs it                                            |
| ------------------ | ------------------------------------------------------------ |
| Microphone         | To hear your requests.                                       |
| Accessibility      | To read buttons and fields, and press them for you.          |
| Input Monitoring   | To stop on Esc twice, pause when you take over, and hear Fn. |
| Screen Recording   | To see the screen while working on a request.                |
| Speech Recognition | Only when your Mac's own recogniser hears for Juvo.          |

<details>
<summary>See the screen</summary>

<p align="center"><img src="assets/readme/shots/permissions.jpg" width="760" alt="Setup step 3: the three models and whether each is installed, then each permission with its reason, Allow buttons, Check again and Restart Juvo."></p>

</details>

### 4. Privacy

One sentence per thing that leaves your computer, or "Nothing is sent". You can also keep Juvo to a single app (**Private Window**): it then sees and acts only there.

<p align="center"><img src="assets/readme/shots/privacy.jpg" width="760" alt="Setup step 4, What is sent, and to whom: Nothing is sent, Juvo thinks and hears on this computer. Below it, a choice between any app and only one app."></p>

### 5. Try it

Start in **Preview**: Juvo shows what it would do and changes nothing. Hold the talk key and say "Open the calculator".

<details>
<summary>See the screen</summary>

<p align="center"><img src="assets/readme/shots/try.jpg" width="760" alt="Setup step 5, Try it: switch to Preview, hold Ctrl+Space and say Open the calculator, then pick a mode: Preview, Assist, Autopilot or Teach."></p>

</details>

After Setup, Juvo lives in the menu bar (the notification area on Windows). A click on its icon opens its panel:

<p align="center"><img src="assets/readme/shots/panel.jpg" width="760" alt="Juvo's panel under its menu-bar icon, over a browser window: Ready, a field to ask, the Live switch, the four modes, and Skills, Activity, Settings and Setup."></p>

## Ask Juvo

| How                                                        | What happens                                                    |
| ---------------------------------------------------------- | --------------------------------------------------------------- |
| Hold <kbd>Ctrl</kbd>+<kbd>Space</kbd> and speak            | Juvo listens while you hold. Let go when you are done.          |
| Hold <kbd>Fn</kbd> and speak (Mac)                         | The same, with one key.                                         |
| Press <kbd>Right Option</kbd> twice (Right Alt)            | Hands-free: Juvo listens for one request and stops when you do. |
| Say "Hey Juvo"                                             | Hands-free, no key. Can be switched off.                        |
| Switch on **Live**                                         | Juvo keeps listening and takes anything said as a request.      |
| Tap <kbd>Ctrl</kbd>+<kbd>Space</kbd>, or the menu-bar icon | Type the request.                                               |

The **Juvo Bar** slides in at the top of the screen. It shows what Juvo hears, the steps it takes, the mode it is in, and where your request goes ("On this device", or the account you chose).

<p align="center"><img src="assets/readme/shots/listening.jpg" width="820" alt="The Juvo Bar while listening: the words heard so far, a level line, the mode Assist and On this device. Juvo's pointer rests beside the mouse pointer."></p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/modes-dark.svg">
  <img src="assets/readme/modes-light.svg" width="100%" alt="Four modes. Preview shows each target and changes nothing. Assist, the default, acts through the app and leaves your pointer alone. Autopilot, opt-in, uses the real mouse and keys when nothing else works. Teach points and explains while you do the clicking.">
</picture>

| Mode          | Use it when                                                              |
| ------------- | ------------------------------------------------------------------------ |
| **Preview**   | You want to see what Juvo would do first. Nothing is changed.            |
| **Assist**    | Every day. Juvo presses buttons through the app; your mouse stays yours. |
| **Autopilot** | An app gives Juvo nothing to press, so it needs the real mouse and keys. |
| **Teach**     | You want to learn the steps. Juvo points; you click and type.            |

Change the mode in the bar or the panel, or say "Juvo, teach me".

<p align="center"><img src="assets/readme/shots/teach.jpg" width="820" alt="Teach mode: a halo around Wikipedia's search field, a numbered badge and a caption that says what to type. Juvo does not type it."></p>

## The Spark, Juvo's pointer

The Spark is the glowing dot of the mascot's curl. It rests just beside your mouse pointer, flies to whatever Juvo is about to use, and comes back when the task is over. Its shape tells you what Juvo is doing:

<p align="center"><img src="assets/readme/shots/spark.jpg" width="820" alt="The Spark's eight shapes: resting, listening, thinking, working, asking, paused, done and stuck."></p>

| Shape         | Meaning                                              |
| ------------- | ---------------------------------------------------- |
| **Resting**   | Small and calm beside your pointer. Juvo is ready.   |
| **Listening** | The dot swells with your voice.                      |
| **Thinking**  | The curl winds round the dot.                        |
| **Working**   | The dot is lit, on the thing Juvo is using.          |
| **Asking**    | A ring round the dot. Juvo waits for your yes or no. |
| **Paused**    | Pale, with two bars. You took over.                  |
| **Done**      | A tick.                                              |
| **Stuck**     | The dot empties and shakes once. The bar says why.   |

Right before each step, a blue **Focus Halo** breathes once around the button or field Juvo is about to use. The Spark never takes your own pointer away, and you can switch it off under Settings → Display.

## You stay in charge

- **Stop at once.** Press <kbd>Esc</kbd> twice, or say "Juvo, stop".
- **Touch the mouse or keyboard and Juvo pauses.** You decide whether it carries on.
- **It asks first** before sending, deleting, paying, signing in, or closing anything. The card waits for you: there is no countdown. Answer with the buttons, <kbd>Enter</kbd> or <kbd>Esc</kbd>, or say "yes" or "no" ("haan", "nahi").
- **What you ask for by name runs at once.** "Close tab" closes the tab; the question is for steps Juvo chose itself.
- **Password fields are never read**, and are blacked out in anything a model sees.

<p align="center"><img src="assets/readme/shots/confirm.jpg" width="820" alt="Juvo asks first: Click Publish changes? with the buttons Do it and Cancel. The halo marks the button on the page, and the Spark shows a ring while it waits."></p>

Everything Juvo does is kept in a local **Activity** log: what it did and where, never what was on the screen, typed or said. You can search, export and delete it.

<p align="center"><img src="assets/readme/shots/activity.jpg" width="760" alt="The Activity tab: a table of when, app, what Juvo did and the result, with search, filters, Export and Delete all."></p>

## Skills

When Juvo finishes a task of several steps, the bar offers **Save as Skill**. Ask the same way next time and Juvo does it again without working it out. Risky steps still ask first.

<p align="center"><img src="assets/readme/shots/done.jpg" width="820" alt="A finished task in the bar: Searched Wikipedia for coconut, its two steps, and a Save as Skill button. The browser shows the Coconut article."></p>

In the **Skills** tab you can rename a skill, change the words that start it, read every step, run, export or delete it, and add a skill someone gave you after reading what it does.

<details>
<summary>See the screen</summary>

<p align="center"><img src="assets/readme/shots/skills.jpg" width="760" alt="The Skills tab: two saved skills with their names, the phrases that start them, their steps, and Run, Export and Delete; below, a box to add a skill someone gave you."></p>

</details>

## What Juvo remembers

- **Notes**: say "remember that …" and Juvo keeps the sentence for later requests.
- **Recent requests**: the last 15, so "do that again for March" works. You can switch this off.

Both stay on your computer, are listed in Settings, and can be forgotten there. If you chose an account to do the thinking, they go along with your requests, and the screen says so.

## For developers

Tauri 2 shell, a Rust core, a TypeScript UI. Local models run on llama.cpp and sherpa-onnx.

To build Juvo from its source you need Rust (stable), Node 24, pnpm 10 and cmake:

```sh
git clone https://github.com/Yash-Koladiya30/Juvo.git
cd Juvo
pnpm install
pnpm tauri dev
```

The checks:

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
pnpm lint && pnpm typecheck && pnpm test
```

- [docs/SPEC.md](docs/SPEC.md): what Juvo is and how it is built
- [docs/PLAN.md](docs/PLAN.md): tasks, decisions and the work log
- [docs/HANDOFF.md](docs/HANDOFF.md): setting up a machine
- [docs/TESTING.md](docs/TESTING.md): checks to run by hand
- [bench/README.md](bench/README.md): how models are measured and chosen
- [tools/shots/](tools/shots/): how this page's screenshots are taken (`tools/shots/build.sh`)

## Licence

[MIT](LICENSE). Free and open source.
