import { describe, expect, it } from "vitest";
import { clampStep, renderStepper, type Step } from "./stepper";

function steps(): Step[] {
  return ["Thinking", "Downloads", "Privacy"].map((title) => {
    const body = document.createElement("div");
    body.textContent = `${title} body`;
    return { id: title.toLowerCase(), title, body };
  });
}

function buttons(root: HTMLElement): string[] {
  return [...root.querySelectorAll(".juvo-step-nav button")].map((b) => b.textContent);
}

describe("the setup stepper", () => {
  it("keeps the step inside the steps there are", () => {
    expect(clampStep(-1, 3)).toBe(0);
    expect(clampStep(7, 3)).toBe(2);
    expect(clampStep(1, 3)).toBe(1);
    expect(clampStep(1, 0)).toBe(0);
  });

  it("shows one step at a time, with its place among the others", () => {
    const root = document.createElement("div");
    const all = steps();
    renderStepper(root, all, 1, { go: () => undefined, finish: () => undefined });
    expect(all.map((s) => s.body.hidden)).toEqual([true, false, true]);
    expect(root.querySelector(".juvo-step-count")?.textContent).toBe("Step 2 of 3");
    const states = [...root.querySelectorAll(".juvo-steps li")].map(
      (li) => (li as HTMLElement).dataset.state,
    );
    expect(states).toEqual(["done", "current", "next"]);
    expect(root.querySelector("[aria-current=step]")?.textContent).toBe("2. Downloads");
    expect(buttons(root)).toEqual(["Back", "Next"]);
  });

  it("moves with Back, Next and the step numbers, and finishes on the last", () => {
    const root = document.createElement("div");
    const all = steps();
    const went: number[] = [];
    let finished = 0;
    const actions = {
      go: (i: number) => went.push(i),
      finish: () => (finished += 1),
    };
    renderStepper(root, all, 1, actions);
    const [back, next] = root.querySelectorAll<HTMLButtonElement>(".juvo-step-nav button");
    back?.click();
    next?.click();
    root.querySelectorAll<HTMLButtonElement>(".juvo-step")[2]?.click();
    expect(went).toEqual([0, 2, 2]);

    renderStepper(root, all, 2, actions);
    expect(buttons(root)).toEqual(["Back", "Done"]);
    root.querySelectorAll<HTMLButtonElement>(".juvo-step-nav button")[1]?.click();
    expect(finished).toBe(1);
  });

  it("the first step goes back only where there is somewhere to go", () => {
    const root = document.createElement("div");
    renderStepper(root, steps(), 0, { go: () => undefined, finish: () => undefined });
    expect(buttons(root)).toEqual(["Next"]);
    let back = 0;
    renderStepper(root, steps(), 0, {
      go: () => undefined,
      back: () => (back += 1),
      finish: () => undefined,
    });
    expect(buttons(root)).toEqual(["Back", "Next"]);
    root.querySelector<HTMLButtonElement>(".juvo-step-nav button")?.click();
    expect(back).toBe(1);
  });

  it("moves each step's content in once and keeps it", () => {
    const root = document.createElement("div");
    const all = steps();
    const field = document.createElement("input");
    all[0]?.body.append(field);
    field.value = "half typed";
    renderStepper(root, all, 0, { go: () => undefined, finish: () => undefined });
    renderStepper(root, all, 2, { go: () => undefined, finish: () => undefined });
    renderStepper(root, all, 0, { go: () => undefined, finish: () => undefined });
    expect(root.querySelectorAll(".juvo-step-body > div")).toHaveLength(3);
    expect(field.value).toBe("half typed");
  });
});
