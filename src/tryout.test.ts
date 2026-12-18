import { describe, expect, it, vi } from "vitest";
import { firstBar, nextBar, type BarView, type Mode } from "./bar";
import { FIRST_REQUEST, renderTryout, tryoutLine } from "./tryout";

const start = firstBar({ hotkey: "Ctrl+Space", problem: null });

function draw(view: BarView) {
  const root = document.createElement("div");
  const actions = { setMode: vi.fn<(mode: Mode) => void>(), ask: vi.fn<(text: string) => void>() };
  renderTryout(root, view, actions);
  const press = (label: string): void => {
    const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
    if (!found) throw new Error(`no button "${label}"`);
    found.click();
  };
  const labels = (): string[] => [...root.querySelectorAll("button")].map((b) => b.textContent);
  return { root, actions, press, labels };
}

describe("try it", () => {
  it("starts by offering Preview, where nothing is changed", () => {
    const { root, actions, press } = draw(start);
    expect(root.textContent).toContain("changes nothing");
    press("Switch to Preview");
    expect(actions.setMode).toHaveBeenCalledWith("preview");
  });

  it("in Preview, asks for one harmless request by voice or without", () => {
    const view = nextBar(start, { state: "mode", mode: "preview" });
    const { root, actions, press, labels } = draw(view);
    expect(labels()).not.toContain("Switch to Preview");
    expect(root.textContent).toContain(`Hold Ctrl+Space and say “${FIRST_REQUEST}”`);
    press("Or try it without speaking");
    expect(actions.ask).toHaveBeenCalledWith(FIRST_REQUEST);
  });

  it("shows what was heard and how the request went", () => {
    let view = nextBar(start, { state: "listening" });
    expect(tryoutLine(view)).toBe("Listening…");
    view = nextBar(view, { state: "said", text: "Open the calculator", language: "english" });
    expect(tryoutLine(view)).toBe("You said: “Open the calculator”");
    view = nextBar(view, { state: "thinking", request: "Open the calculator" });
    expect(tryoutLine(view)).toBe("Thinking…");
    view = nextBar(view, { state: "finished", summary: "Would open Calculator." });
    expect(tryoutLine(view)).toBe("Would open Calculator.");
    expect(draw(view).root.querySelector('[role="status"]')?.textContent).toBe(
      "Would open Calculator.",
    );
  });

  it("explains a microphone problem instead of staying silent", () => {
    const view = nextBar(start, { state: "failed", problem: "microphone_permission" });
    expect(tryoutLine(view)).toContain("needs the microphone");
  });

  it("lists the modes and switches between them", () => {
    const view = nextBar(start, { state: "mode", mode: "preview" });
    const { root, actions, press, labels } = draw(view);
    expect(root.querySelector('[data-done="true"] .juvo-setup-name')?.textContent).toBe("Preview");
    expect(labels()).not.toContain("Use Preview");
    press("Use Assist");
    expect(actions.setMode).toHaveBeenCalledWith("assist");
    expect(root.textContent).toContain("press Esc twice");
  });
});
