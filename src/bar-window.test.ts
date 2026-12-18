import { describe, expect, it } from "vitest";
import { IDLE_MS, showing, SUMMARY_MS, windowHeight } from "./bar-window";

describe("the bar's window", () => {
  it("stays while Juvo listens, works, waits or asks", () => {
    for (const phase of ["listening", "thinking", "working", "paused", "confirm"] as const) {
      expect(showing(phase, false)).toEqual({ visible: true, hideAfter: null });
    }
  });

  it("shows a result for a while, then goes", () => {
    expect(showing("summary", false)).toEqual({ visible: true, hideAfter: SUMMARY_MS });
    expect(showing("idle", false)).toEqual({ visible: false, hideAfter: IDLE_MS });
  });

  it("stays while the user is typing in it", () => {
    expect(showing("idle", true)).toEqual({ visible: true, hideAfter: null });
    expect(showing("summary", true)).toEqual({ visible: true, hideAfter: null });
  });

  it("keeps the window's height within limits", () => {
    expect(windowHeight(71.2)).toBe(72);
    expect(windowHeight(10)).toBe(64);
    expect(windowHeight(5000)).toBe(640);
  });
});
