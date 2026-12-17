/** Codes from `src-tauri/src/listening.rs`. */
export type Problem =
  | "microphone_permission"
  | "no_microphone"
  | "microphone_failed"
  | "hotkey_taken"
  | "hotkey_failed";

export type ListeningUpdate =
  | { state: "listening" }
  | { state: "level"; level: number }
  | { state: "heard"; seconds: number }
  | { state: "cancelled" }
  | { state: "failed"; problem: Problem };

export interface ListeningStatus {
  hotkey: string;
  problem: Problem | null;
}

export interface ListeningView {
  hotkey: string;
  listening: boolean;
  level: number;
  message: string;
}

function explain(problem: Problem, hotkey: string): string {
  switch (problem) {
    case "microphone_permission":
      return "Juvo needs the microphone to hear you. Allow it in your system's privacy settings, then hold the key again.";
    case "no_microphone":
      return "No microphone found. Connect one, or tap the key to type.";
    case "microphone_failed":
      return "The microphone did not start. Another app may be using it.";
    case "hotkey_taken":
      return `${hotkey} is already used by your system or another app. Choose a different key in settings.`;
    case "hotkey_failed":
      return `${hotkey} could not be set. Choose a different key in settings.`;
  }
}

export function firstView(status: ListeningStatus): ListeningView {
  return {
    hotkey: status.hotkey,
    listening: false,
    level: 0,
    message: status.problem
      ? explain(status.problem, status.hotkey)
      : `Hold ${status.hotkey} to talk, or tap it to type.`,
  };
}

export function nextView(view: ListeningView, update: ListeningUpdate): ListeningView {
  const idle = { ...view, listening: false, level: 0 };
  switch (update.state) {
    case "listening":
      return { ...view, listening: true, level: 0, message: "Listening…" };
    case "level":
      return view.listening ? { ...view, level: update.level } : view;
    case "heard":
      return {
        ...idle,
        message: `Heard ${update.seconds.toFixed(1)} s. Speech recognition is not built yet, so nothing was done with it.`,
      };
    case "cancelled":
      return { ...idle, message: "Cancelled." };
    case "failed":
      return { ...idle, message: explain(update.problem, view.hotkey) };
  }
}

/** Draws the view into `root`. Placeholder until the Juvo Bar (M4). */
export function renderListening(root: HTMLElement, view: ListeningView): void {
  let message = root.querySelector<HTMLElement>(".juvo-listening-message");
  let meter = root.querySelector<HTMLElement>(".juvo-listening-meter");
  if (!message || !meter) {
    message = document.createElement("p");
    message.className = "juvo-listening-message";
    message.setAttribute("role", "status");
    meter = document.createElement("div");
    meter.className = "juvo-listening-meter";
    meter.setAttribute("aria-hidden", "true");
    root.replaceChildren(message, meter);
  }
  // Only touch the text when it changes, or screen readers repeat it.
  if (message.textContent !== view.message) message.textContent = view.message;
  root.dataset.listening = String(view.listening);
  meter.style.setProperty("--level", view.level.toFixed(2));
}
