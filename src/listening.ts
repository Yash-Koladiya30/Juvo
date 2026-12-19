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

/**
 * The keys that talk besides the talk key, by their names on the keyboard;
 * null where there is none or Juvo cannot watch it yet.
 */
export interface TalkKeyNames {
  /** Held to talk (Fn on a Mac). */
  hold: string | null;
  /** Pressed twice to talk hands-free (Right Option, Right Alt). */
  twice: string | null;
}

export const NO_TALK_KEYS: TalkKeyNames = { hold: null, twice: null };

export interface ListeningStatus {
  hotkey: string;
  problem: Problem | null;
  talk_keys?: TalkKeyNames;
  /** Live is on now (it is kept from the last time Juvo ran). */
  live?: boolean;
}

export interface ListeningView {
  hotkey: string;
  /** Fn and Right Option, when Juvo watches them. */
  keys: TalkKeyNames;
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

/** How to start talking, with every way this computer has. */
export function invite(hotkey: string, wake: boolean, keys: TalkKeyNames = NO_TALK_KEYS): string {
  const hold = keys.hold ? `${hotkey} or ${keys.hold}` : hotkey;
  const start = wake ? `Say “Hey Juvo”, hold ${hold} to talk` : `Hold ${hold} to talk`;
  return keys.twice
    ? `${start}, or press ${keys.twice} twice and just speak. Tap ${hotkey} to type.`
    : `${start}, or tap it to type.`;
}

/** Shown while Live is on and nothing is happening. */
export const LIVE_INVITE = "Live: just speak. Juvo takes what it hears as a request.";

export function firstView(status: ListeningStatus): ListeningView {
  const keys = status.talk_keys ?? NO_TALK_KEYS;
  const live = status.live ?? false;
  return {
    hotkey: status.hotkey,
    keys,
    wake: false,
    live,
    listening: false,
    level: 0,
    message: status.problem
      ? explain(status.problem, status.hotkey)
      : live
        ? LIVE_INVITE
        : invite(status.hotkey, false, keys),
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
          view.message === invite(view.hotkey, false, view.keys)
            ? invite(view.hotkey, true, view.keys)
            : view.message,
      };
    case "live_ready":
      return { ...view, live: true, message: LIVE_INVITE };
    case "live_off":
      return { ...view, live: false, message: invite(view.hotkey, view.wake, view.keys) };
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
