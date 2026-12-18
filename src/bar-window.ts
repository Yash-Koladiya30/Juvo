/**
 * When the Juvo Bar's own window is on screen. It comes when Juvo has
 * something to show and goes by itself afterwards, so it is never in the
 * way; while the user is typing in it, it stays.
 */

import type { Phase } from "./bar";

/** How long a result stays before the bar goes away. */
export const SUMMARY_MS = 6000;
/** A short pause before an idle bar goes, so it does not flicker. */
export const IDLE_MS = 1500;

export interface Showing {
  visible: boolean;
  /** Hide after this many milliseconds, unless something changes first. */
  hideAfter: number | null;
}

/**
 * `typing`: the user opened the bar to type and has not left it.
 */
export function showing(phase: Phase, typing: boolean): Showing {
  switch (phase) {
    case "listening":
    case "thinking":
    case "working":
    case "paused":
    case "confirm":
      return { visible: true, hideAfter: null };
    case "summary":
      return { visible: true, hideAfter: typing ? null : SUMMARY_MS };
    case "idle":
      return typing ? { visible: true, hideAfter: null } : { visible: false, hideAfter: IDLE_MS };
  }
}

/** The window's height for a bar this tall, within sensible limits. */
export function windowHeight(barHeight: number): number {
  return Math.min(640, Math.max(64, Math.ceil(barHeight)));
}
