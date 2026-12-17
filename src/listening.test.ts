import { describe, expect, it } from "vitest";
import { firstView, nextView, renderListening, type ListeningUpdate } from "./listening";

const start = firstView({ hotkey: "Ctrl+Space", problem: null });

function after(...updates: ListeningUpdate[]) {
  return updates.reduce(nextView, start);
}

describe("listening view", () => {
  it("says how to start", () => {
    expect(start.message).toBe("Hold Ctrl+Space to talk, or tap it to type.");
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
      { state: "heard", seconds: 2.44 },
    );
    expect(done).toMatchObject({ listening: false, level: 0 });
    expect(done.message).toContain("Heard 2.4 s");
  });

  it("goes back to idle on cancel and failure", () => {
    expect(after({ state: "listening" }, { state: "cancelled" }).listening).toBe(false);
    const failed = after({ state: "listening" }, { state: "failed", problem: "no_microphone" });
    expect(failed.listening).toBe(false);
    expect(failed.message).toContain("No microphone");
  });
});

describe("renderListening", () => {
  it("announces the message and updates in place", () => {
    const root = document.createElement("section");
    renderListening(root, start);
    const message = root.querySelector("[role=status]");
    expect(message?.textContent).toBe(start.message);
    renderListening(root, after({ state: "listening" }, { state: "level", level: 0.5 }));
    expect(root.querySelector("[role=status]")).toBe(message);
    expect(message?.textContent).toBe("Listening…");
    expect(root.dataset.listening).toBe("true");
    const meter = root.querySelector<HTMLElement>(".juvo-listening-meter");
    expect(meter?.style.getPropertyValue("--level")).toBe("0.50");
  });
});
