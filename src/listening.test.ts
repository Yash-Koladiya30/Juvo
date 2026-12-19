import { describe, expect, it } from "vitest";
import { LIVE_INVITE, firstView, invite, nextView, type ListeningUpdate } from "./listening";

const start = firstView({ hotkey: "Ctrl+Space", problem: null });

function after(...updates: ListeningUpdate[]) {
  return updates.reduce(nextView, start);
}

describe("listening view", () => {
  it("says how to start", () => {
    expect(start.message).toBe("Hold Ctrl+Space to talk, or tap it to type.");
  });

  it("starts in Live when Live was kept on", () => {
    const live = firstView({ hotkey: "Ctrl+Space", problem: null, live: true });
    expect(live.live).toBe(true);
    expect(live.message).toBe(LIVE_INVITE);
  });

  it("explains a hotkey that another app holds", () => {
    const view = firstView({ hotkey: "Ctrl+Space", problem: "hotkey_taken" });
    expect(view.message).toContain("Ctrl+Space is already used");
  });

  it("follows the sound level only while listening", () => {
    expect(after({ state: "listening" }, { state: "level", level: 0.6 }).level).toBe(0.6);
    expect(after({ state: "level", level: 0.6 }).level).toBe(0);
    const done = after(
      { state: "listening" },
      { state: "level", level: 0.6 },
      { state: "heard", seconds: 2.44, recognising: false },
    );
    expect(done).toMatchObject({ listening: false, level: 0 });
    expect(done.message).toContain("Heard 2.4 s");
    expect(done.message).toContain("no speech model");
  });

  it("shows words as they are made out, then the whole request", () => {
    const talking = after({ state: "listening" }, { state: "partial", text: "open the" });
    expect(talking).toMatchObject({ listening: true, message: "open the…" });
    const working = nextView(talking, { state: "heard", seconds: 2, recognising: true });
    expect(working.message).toBe("Working out what you said…");
    const late = nextView(working, { state: "partial", text: "open the calc" });
    expect(late.message).toBe("Working out what you said…");
    const said = nextView(late, {
      state: "said",
      text: "Open the calculator.",
      language: "english",
    });
    expect(said).toMatchObject({ listening: false, message: "You said: “Open the calculator.”" });
  });

  it("mentions the wake word once Juvo listens for it", () => {
    expect(after({ state: "wake_ready" })).toMatchObject({
      wake: true,
      message: "Say “Hey Juvo”, hold Ctrl+Space to talk, or tap it to type.",
    });
    const busy = after({ state: "listening" }, { state: "wake_ready" });
    expect(busy).toMatchObject({ wake: true, message: "Listening…" });
    const problem = nextView(firstView({ hotkey: "Ctrl+Space", problem: "hotkey_taken" }), {
      state: "wake_ready",
    });
    expect(problem.message).toContain("already used");
  });

  it("says so when nothing was said or speech failed", () => {
    expect(after({ state: "listening" }, { state: "no_speech" }).message).toBe(
      "I didn't hear anything. Hold Ctrl+Space and speak.",
    );
    const failed = after({ state: "listening" }, { state: "failed", problem: "speech_failed" });
    expect(failed.message).toContain("could not work out");
  });

  it("goes back to idle on cancel and failure", () => {
    expect(after({ state: "listening" }, { state: "cancelled" }).listening).toBe(false);
    const failed = after({ state: "listening" }, { state: "failed", problem: "no_microphone" });
    expect(failed.listening).toBe(false);
    expect(failed.message).toContain("No microphone");
  });

  it("says so while Live is on, and goes back to the usual invitation after", () => {
    const start = firstView({ hotkey: "Ctrl+Space", problem: null });
    const live = nextView(start, { state: "live_ready" });
    expect(live.live).toBe(true);
    expect(live.message).toContain("Live: just speak.");
    const off = nextView(live, { state: "live_off" });
    expect(off.live).toBe(false);
    expect(off.message).toContain("Hold Ctrl+Space to talk");
  });

  it("names Fn and Right Option when Juvo watches them", () => {
    const mac = { hold: "Fn", twice: "Right Option" };
    expect(invite("Ctrl+Space", false, mac)).toBe(
      "Hold Ctrl+Space or Fn to talk, or press Right Option twice and just speak. Tap Ctrl+Space to type.",
    );
    expect(invite("Ctrl+Space", true, { hold: null, twice: "Right Alt" })).toBe(
      "Say “Hey Juvo”, hold Ctrl+Space to talk, or press Right Alt twice and just speak. Tap Ctrl+Space to type.",
    );
    // Not watched (no Input Monitoring yet): only the talk key.
    expect(invite("Ctrl+Space", false)).toBe("Hold Ctrl+Space to talk, or tap it to type.");
    const view = firstView({ hotkey: "Ctrl+Space", problem: null, talk_keys: mac });
    expect(view.message).toContain("Fn");
    // "Hey Juvo" becoming ready keeps the keys in the invitation.
    expect(nextView(view, { state: "wake_ready" }).message).toBe(invite("Ctrl+Space", true, mac));
  });
});
