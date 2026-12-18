import { describe, expect, it } from "vitest";
import type { TaskUpdate } from "./bar";
import {
  idleRibbon,
  nextRibbon,
  renderRibbon,
  renderScene,
  ribbonShare,
  type OverlayScene,
} from "./overlay";

function scene(items: OverlayScene["items"], scale = 1): OverlayScene {
  return { items, origin: { x: 100, y: 50 }, scale };
}

describe("renderScene", () => {
  it("puts the halo on the target, in the window's own coordinates", () => {
    const root = document.createElement("div");
    renderScene(root, scene([{ kind: "halo", rect: { x: 300, y: 250, width: 80, height: 24 } }]));
    const halo = root.querySelector<HTMLElement>(".juvo-halo");
    expect(halo?.style.left).toBe("200px");
    expect(halo?.style.top).toBe("200px");
    expect(halo?.style.width).toBe("80px");
    expect(halo?.style.height).toBe("24px");
  });

  it("turns physical pixels into CSS pixels", () => {
    const root = document.createElement("div");
    const halo = { kind: "halo", rect: { x: 300, y: 250, width: 80, height: 24 } } as const;
    renderScene(root, scene([halo], 2));
    const node = root.querySelector<HTMLElement>(".juvo-halo");
    expect([node?.style.left, node?.style.width]).toEqual(["100px", "40px"]);
    // A scale of zero would divide by zero: treat it as one.
    renderScene(root, scene([halo], 0));
    expect(root.querySelector<HTMLElement>(".juvo-halo")?.style.left).toBe("200px");
  });

  it("draws Teach marks: an arrow, a numbered badge and a caption", () => {
    const root = document.createElement("div");
    renderScene(
      root,
      scene([
        { kind: "arrow", from: { x: 100, y: 50 }, to: { x: 400, y: 450 } },
        { kind: "badge", at: { x: 400, y: 450 }, label: "1" },
        { kind: "caption", at: { x: 420, y: 460 }, text: "Click Insert" },
      ]),
    );
    const arrow = root.querySelector<HTMLElement>(".juvo-arrow");
    expect(arrow?.style.width).toBe("500px");
    expect(arrow?.style.transform).toBe("rotate(0.9273rad)");
    expect(root.querySelector(".juvo-badge")?.textContent).toBe("1");
    expect(root.querySelector(".juvo-caption")?.textContent).toBe("Click Insert");
  });

  it("replaces the scene before, and an empty one clears it", () => {
    const root = document.createElement("div");
    renderScene(root, scene([{ kind: "badge", at: { x: 0, y: 0 }, label: "1" }]));
    renderScene(root, scene([{ kind: "badge", at: { x: 0, y: 0 }, label: "2" }]));
    expect(root.children.length).toBe(1);
    expect(root.textContent).toBe("2");
    renderScene(root, scene([]));
    expect(root.children.length).toBe(0);
  });

  it("never treats screen text as markup", () => {
    const root = document.createElement("div");
    renderScene(root, scene([{ kind: "caption", at: { x: 0, y: 0 }, text: "<img src=x>" }]));
    expect(root.querySelector("img")).toBeNull();
  });
});

describe("progress ribbon", () => {
  const run = (...updates: TaskUpdate[]) => updates.reduce(nextRibbon, idleRibbon);
  const step: TaskUpdate = { state: "step", why: null, target: null };

  it("is hidden until a task starts", () => {
    expect(ribbonShare(idleRibbon)).toBe(0);
    expect(run(step)).toEqual(idleRibbon);
  });

  it("always moves forward and only fills when the task is finished", () => {
    const shares = [1, 2, 3, 10, 40].map((n) =>
      ribbonShare(run({ state: "thinking", request: "x" }, ...Array<TaskUpdate>(n).fill(step))),
    );
    expect(shares).toEqual([...shares].sort((a, b) => a - b));
    expect(shares.at(-1)).toBeLessThan(1);
    expect(ribbonShare(run({ state: "thinking", request: "x" }))).toBeGreaterThan(0);
    const done = run({ state: "thinking", request: "x" }, step, {
      state: "finished",
      summary: "ok",
    });
    expect(ribbonShare(done)).toBe(1);
  });

  it("goes away when the task stops or gives up", () => {
    expect(run({ state: "thinking", request: "x" }, step, { state: "stopped" })).toEqual(
      idleRibbon,
    );
    expect(run({ state: "thinking", request: "x" }, { state: "gave_up", reason: "no" })).toEqual(
      idleRibbon,
    );
  });

  it("draws its share", () => {
    const node = document.createElement("div");
    renderRibbon(
      node,
      run({ state: "thinking", request: "x" }, { state: "finished", summary: "ok" }),
    );
    expect(node.dataset.shown).toBe("true");
    expect(node.style.getPropertyValue("--share")).toBe("1.000");
    renderRibbon(node, idleRibbon);
    expect(node.dataset.shown).toBe("false");
  });
});
