/** Codes from `src-tauri/src/listening.rs`. */
export type Problem =
  | "microphone_permission"
  | "no_microphone"
  | "microphone_failed"
  | "hotkey_taken"
  | "hotkey_failed"
  | "speech_failed";

export type ListeningUpdate =
  | { state: "wake_ready" }
  | { state: "live_ready" }
  | { state: "live_off" }
  | { state: "listening" }
  | { state: "level"; level: number }
  | { state: "partial"; text: string }
  | { state: "heard"; seconds: number; recognising: boolean }
  | { state: "said"; text: string; language: "english" | "hindi" | null }
  | { state: "no_speech" }
  | { state: "cancelled" }
  | { state: "failed"; problem: Problem };

export interface ListeningStatus {
  hotkey: string;
  problem: Problem | null;
}

export interface ListeningView {
  hotkey: string;
  /** Juvo is also listening for "Hey Juvo". */
  wake: boolean;
  /** Live: anything said is taken as a request. */
  live: boolean;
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
    case "speech_failed":
      return "Juvo could not work out what you said. Please try again.";
  }
}

function invite(hotkey: string, wake: boolean): string {
  return wake
    ? `Say “Hey Juvo”, hold ${hotkey} to talk, or tap it to type.`
    : `Hold ${hotkey} to talk, or tap it to type.`;
}

/** Shown while Live is on and nothing is happening. */
export const LIVE_INVITE = "Live: just speak. Juvo takes what it hears as a request.";

export function firstView(status: ListeningStatus): ListeningView {
  return {
    hotkey: status.hotkey,
    wake: false,
    live: false,
    listening: false,
    level: 0,
    message: status.problem ? explain(status.problem, status.hotkey) : invite(status.hotkey, false),
  };
}

export function nextView(view: ListeningView, update: ListeningUpdate): ListeningView {
  const idle = { ...view, listening: false, level: 0 };
  switch (update.state) {
    case "wake_ready":
      // Replace the first invitation, but never a message about something else.
      return {
        ...view,
        wake: true,
        message:
          view.message === invite(view.hotkey, false) ? invite(view.hotkey, true) : view.message,
      };
    case "live_ready":
      return { ...view, live: true, message: LIVE_INVITE };
    case "live_off":
      return { ...view, live: false, message: invite(view.hotkey, view.wake) };
    case "listening":
      return { ...view, listening: true, level: 0, message: "Listening…" };
    case "level":
      return view.listening ? { ...view, level: update.level } : view;
    case "partial":
      // Shown only while the key is held; a late one must not replace the result.
      return view.listening ? { ...view, message: `${update.text}…` } : view;
    case "heard":
      return {
        ...idle,
        message: update.recognising
          ? "Working out what you said…"
          : `Heard ${update.seconds.toFixed(1)} s, but no speech model is installed yet, so Juvo cannot turn it into words.`,
      };
    case "said":
      return { ...idle, message: `You said: “${update.text}”` };
    case "no_speech":
      return { ...idle, message: `I didn't hear anything. Hold ${view.hotkey} and speak.` };
    case "cancelled":
      return { ...idle, message: "Cancelled." };
    case "failed":
      return { ...idle, message: explain(update.problem, view.hotkey) };
  }
}
