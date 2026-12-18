import { describe, expect, it, vi } from "vitest";
import {
  destinationLabel,
  firstBar,
  headline,
  nextBar,
  phaseOf,
  renderBar,
  type BarActions,
  type BarUpdate,
} from "./bar";

const start = firstBar({ hotkey: "Ctrl+Space", problem: null });

function after(...updates: BarUpdate[]) {
  return updates.reduce(nextBar, start);
}

function actions(): BarActions {
  return { answer: vi.fn(), resume: vi.fn(), stop: vi.fn(), setMode: vi.fn(), ask: vi.fn() };
}

describe("bar states", () => {
  it("starts idle, in Assist, on this device", () => {
    expect(phaseOf(start)).toBe("idle");
    expect(start.mode).toBe("assist");
    expect(headline(start)).toBe("Hold Ctrl+Space to talk, or tap it to type.");
    expect(destinationLabel(start.cloud)).toBe("On this device");
  });

  it("listens, then thinks, then works through steps", () => {
    const listening = after({ state: "listening" }, { state: "partial", text: "open the" });
    expect(phaseOf(listening)).toBe("listening");
    expect(headline(listening)).toBe("open the…");
    const thinking = nextBar(listening, { state: "said", text: "Open Notes.", language: null });
    const asked = nextBar(thinking, { state: "thinking", request: "Open Notes." });
    expect(phaseOf(asked)).toBe("thinking");
    expect(headline(asked)).toBe("Thinking…");
    const working = [
      { state: "step", why: "open the app", target: null },
      { state: "step", why: null, target: "New Note" },
    ].reduce<ReturnType<typeof after>>((v, u) => nextBar(v, u as BarUpdate), asked);
    expect(phaseOf(working)).toBe("working");
    expect(working.steps).toEqual([
      { text: "open the app", done: true },
      { text: "Use “New Note”", done: false },
    ]);
    expect(headline(working)).toBe("Use “New Note”");
  });

  it("finishes with a summary and marks every step done", () => {
    const done = after(
      { state: "thinking", request: "x" },
      { state: "step", why: "click Save", target: "Save" },
      { state: "finished", summary: "Saved the note." },
    );
    expect(phaseOf(done)).toBe("summary");
    expect(done.summary).toEqual({ text: "Saved the note.", ok: true });
    expect(done.steps.every((s) => s.done)).toBe(true);
  });

  it("says why it gave up and leaves the unfinished step open", () => {
    const gaveUp = after(
      { state: "thinking", request: "x" },
      { state: "step", why: "click Save", target: "Save" },
      { state: "gave_up", reason: "The Save button did nothing." },
    );
    expect(gaveUp.summary).toEqual({ text: "The Save button did nothing.", ok: false });
    expect(gaveUp.steps[0]?.done).toBe(false);
    expect(after({ state: "thinking", request: "x" }, { state: "stopped" }).summary?.text).toBe(
      "Stopped.",
    );
  });

  it("asks before a sensitive step and counts down", () => {
    const asking = after(
      { state: "thinking", request: "x" },
      { state: "step", why: "send the email", target: "Send" },
      { state: "confirm", question: "Send email to Priya with 1 attachment?", seconds: 10 },
      { state: "tick" },
      { state: "tick" },
    );
    expect(phaseOf(asking)).toBe("confirm");
    expect(asking.confirm).toMatchObject({ seconds: 10, left: 8 });
    expect(headline(asking)).toBe("Send email to Priya with 1 attachment?");
    const answered = nextBar(asking, { state: "confirm_closed" });
    expect(phaseOf(answered)).toBe("working");
    // The countdown never goes below zero, and a stray tick changes nothing.
    const zero = Array.from({ length: 20 }).reduce<typeof asking>(
      (v) => nextBar(v, { state: "tick" }),
      asking,
    );
    expect(zero.confirm?.left).toBe(0);
    expect(nextBar(start, { state: "tick" })).toBe(start);
  });

  it("pauses only while working, and pausing closes the confirm card", () => {
    expect(phaseOf(after({ state: "paused" }))).toBe("idle");
    const paused = after(
      { state: "thinking", request: "x" },
      { state: "confirm", question: "Delete it?", seconds: 10 },
      { state: "paused" },
    );
    expect(phaseOf(paused)).toBe("paused");
    expect(paused.confirm).toBeNull();
    expect(headline(paused)).toBe("Paused. You took over.");
    expect(phaseOf(nextBar(paused, { state: "resumed" }))).toBe("thinking");
  });

  it("clears the last result when the user speaks again", () => {
    const again = after(
      { state: "thinking", request: "x" },
      { state: "finished", summary: "Done." },
      { state: "listening" },
    );
    expect(again.summary).toBeNull();
    expect(phaseOf(again)).toBe("listening");
  });

  it("shows the mode and where requests go", () => {
    const cloud = after(
      { state: "mode", mode: "teach" },
      { state: "destination", cloud: "Anthropic" },
    );
    expect(cloud.mode).toBe("teach");
    expect(destinationLabel(cloud.cloud)).toBe("→ Anthropic");
  });
});

describe("renderBar", () => {
  it("draws the phase, steps, mode and destination, updating in place", () => {
    const root = document.createElement("section");
    const act = actions();
    renderBar(root, start, act);
    const line = root.querySelector("[role=status]");
    expect(line?.textContent).toBe(headline(start));
    expect(root.dataset.phase).toBe("idle");
    expect(root.querySelector<HTMLSelectElement>("#juvo-mode")?.value).toBe("assist");
    expect(root.querySelector(".juvo-bar-where")?.textContent).toBe("On this device");
    // The mascot is decoration: screen readers skip it.
    expect(root.querySelector<HTMLImageElement>("img.juvo-bar-mark")?.alt).toBe("");

    const working = after(
      { state: "thinking", request: "x" },
      { state: "step", why: "open Mail", target: null },
      { state: "step", why: "attach the invoice", target: null },
    );
    renderBar(root, working, act);
    expect(root.querySelector("[role=status]")).toBe(line);
    expect(root.dataset.phase).toBe("working");
    const items = [...root.querySelectorAll("li")];
    expect(items.map((li) => li.textContent)).toEqual(["open Mail", "attach the invoice"]);
    expect(items[1]?.getAttribute("aria-current")).toBe("step");
    expect(items[0]?.dataset.done).toBe("true");
  });

  it("keeps only the latest steps but numbers them truthfully", () => {
    const root = document.createElement("section");
    const many = Array.from({ length: 7 }).reduce<ReturnType<typeof after>>(
      (v, _, i) => nextBar(v, { state: "step", why: `step ${String(i + 1)}`, target: null }),
      after({ state: "thinking", request: "x" }),
    );
    renderBar(root, many, actions());
    const list = root.querySelector("ol");
    expect(list?.children.length).toBe(4);
    expect(list?.start).toBe(4);
    expect(list?.lastElementChild?.textContent).toBe("step 7");
  });

  it("confirm card: buttons and keys answer, countdown shows", () => {
    const root = document.createElement("section");
    document.body.append(root);
    const act = actions();
    const asking = after(
      { state: "thinking", request: "x" },
      { state: "confirm", question: "Send it?", seconds: 10 },
      { state: "tick" },
    );
    renderBar(root, asking, act);
    const card = root.querySelector<HTMLElement>("[role=alertdialog]");
    if (!card) throw new Error("no confirm card");
    expect(card.textContent).toContain("Send it?");
    expect(document.activeElement).toBe(card);
    expect(card.querySelector(".juvo-ring")?.textContent).toBe("9");
    const [doIt, cancel] = [...card.querySelectorAll("button")];
    doIt?.click();
    cancel?.click();
    card.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    card.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    card.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    expect(vi.mocked(act.answer).mock.calls).toEqual([[true], [false], [true], [false]]);
    renderBar(root, nextBar(asking, { state: "confirm_closed" }), act);
    expect(root.querySelector<HTMLElement>(".juvo-bar-card")?.hidden).toBe(true);
    // With the card closed, keys on it do nothing.
    card.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(act.answer).toHaveBeenCalledTimes(4);
    root.remove();
  });

  it("paused card resumes or stops, and the mode menu reports the choice", () => {
    const root = document.createElement("section");
    const act = actions();
    renderBar(root, after({ state: "thinking", request: "x" }, { state: "paused" }), act);
    const buttons = [...root.querySelectorAll<HTMLButtonElement>(".juvo-bar-card button")];
    expect(buttons.map((b) => b.textContent)).toEqual(["Resume", "Cancel"]);
    buttons[0]?.click();
    buttons[1]?.click();
    expect(act.resume).toHaveBeenCalledOnce();
    expect(act.stop).toHaveBeenCalledOnce();
    const mode = root.querySelector<HTMLSelectElement>("#juvo-mode");
    if (!mode) throw new Error("no mode menu");
    mode.value = "preview";
    mode.dispatchEvent(new Event("change"));
    expect(act.setMode).toHaveBeenCalledWith("preview");
  });

  it("sends a typed request once and clears the field", () => {
    const root = document.createElement("section");
    const act = actions();
    renderBar(root, start, act);
    const input = root.querySelector<HTMLInputElement>("#juvo-ask");
    const form = root.querySelector("form");
    if (!input || !form) throw new Error("no request field");
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(act.ask).not.toHaveBeenCalled();
    input.value = "  open Notes ";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(act.ask).toHaveBeenCalledExactlyOnceWith("open Notes");
    expect(input.value).toBe("");
  });

  it("offers Juvo's main window only where it is asked to", () => {
    const root = document.createElement("section");
    const openMain = vi.fn();
    const none = {
      answer: vi.fn(),
      resume: vi.fn(),
      stop: vi.fn(),
      setMode: vi.fn(),
      ask: vi.fn(),
    };
    renderBar(root, firstBar({ hotkey: "Ctrl+Space", problem: null }), none);
    expect(root.querySelector(".juvo-bar-more")).toBeNull();
    // The bar and its text can be dragged; its controls cannot.
    expect(root.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(root.querySelector("select")?.hasAttribute("data-tauri-drag-region")).toBe(false);

    const own = document.createElement("section");
    renderBar(own, firstBar({ hotkey: "Ctrl+Space", problem: null }), { ...none, openMain });
    own.querySelector<HTMLButtonElement>(".juvo-bar-more")?.click();
    expect(openMain).toHaveBeenCalledOnce();
  });

  it("offers to save a finished task as a skill, named after the request", () => {
    const root = document.createElement("section");
    const saveSkill = vi.fn<(name: string) => void>();
    const actions = {
      answer: vi.fn(),
      resume: vi.fn(),
      stop: vi.fn(),
      setMode: vi.fn(),
      ask: vi.fn(),
      saveSkill,
    };
    let view = nextBar(firstBar({ hotkey: "Ctrl+Space", problem: null }), {
      state: "thinking",
      request: "do my weekly report",
    });
    view = nextBar(view, { state: "finished", summary: "Report done." });
    renderBar(root, view, actions);
    const save = root.querySelector<HTMLButtonElement>(".juvo-bar-save");
    expect(save?.hidden).toBe(true);
    view = nextBar(view, { state: "skill_offer", steps: 4 });
    renderBar(root, view, actions);
    expect(save?.hidden).toBe(false);
    save?.click();
    expect(saveSkill).toHaveBeenCalledWith("do my weekly report");
    // Saved: the offer goes and the bar says so.
    view = nextBar(view, { state: "skill_saved", ok: true });
    renderBar(root, view, actions);
    expect(save?.hidden).toBe(true);
    expect(root.textContent).toContain("Saved as a skill.");
    // A new request also takes an old offer away.
    const again = nextBar(nextBar(view, { state: "skill_offer", steps: 2 }), {
      state: "thinking",
      request: "x",
    });
    expect(again.offer).toBeNull();
  });
});
