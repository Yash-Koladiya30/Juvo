import { describe, expect, it } from "vitest";
import type { OverlayScene } from "./overlay";
import {
  hiddenSpark,
  moveSpark,
  nextSpark,
  renderSpark,
  SPARK_BESIDE,
  sparkPlace,
  sparkTarget,
  type Spark,
  type SparkUpdate,
} from "./spark";

function after(...updates: SparkUpdate[]): Spark {
  return updates.reduce(nextSpark, hiddenSpark);
}

const scene = (x: number, y: number): OverlayScene => ({
  items: [{ kind: "halo", rect: { x, y, width: 80, height: 30 } }],
  origin: { x: 0, y: 0 },
  scale: 1,
});

describe("the Spark", () => {
  it("is hidden until Juvo listens or thinks", () => {
    expect(hiddenSpark.state).toBe("hidden");
    expect(after({ state: "level", level: 0.5 }).state).toBe("hidden");
    expect(after({ state: "step", why: null, target: null }).state).toBe("hidden");
  });

  it("glows with the voice while listening, then waits for the task", () => {
    const heard = after({ state: "listening" }, { state: "level", level: 0.7 });
    expect(heard).toMatchObject({ state: "listening", level: 0.7, at: null });
    expect(nextSpark(heard, { state: "said", text: "x", language: null }).state).toBe("thinking");
    expect(nextSpark(heard, { state: "no_speech" }).state).toBe("hidden");
    expect(nextSpark(heard, { state: "cancelled" }).state).toBe("hidden");
  });

  it("follows a task from thinking to done", () => {
    let spark = after({ state: "thinking", request: "r" });
    expect(spark.state).toBe("thinking");
    spark = nextSpark(spark, { state: "step", why: "w", target: null });
    expect(spark.state).toBe("working");
    spark = nextSpark(spark, { state: "paused" });
    expect(spark.state).toBe("paused");
    spark = nextSpark(spark, { state: "resumed" });
    expect(spark.state).toBe("working");
    expect(nextSpark(spark, { state: "finished", summary: "s" }).state).toBe("done");
    expect(nextSpark(spark, { state: "gave_up", reason: "r" }).state).toBe("problem");
    expect(nextSpark(spark, { state: "stopped" })).toEqual(hiddenSpark);
    expect(
      nextSpark(nextSpark(spark, { state: "finished", summary: "s" }), { state: "gone" }),
    ).toEqual(hiddenSpark);
  });

  it("waits for an answer while asking, then works on", () => {
    const spark = after({ state: "thinking", request: "r" }, { state: "confirm", question: "q" });
    expect(spark).toMatchObject({ state: "asking" });
    expect(nextSpark(spark, { state: "confirm_closed" })).toMatchObject({ state: "working" });
  });

  it("holds its place when the user speaks during a task", () => {
    const working = after(
      { state: "thinking", request: "r" },
      { state: "step", why: null, target: null },
    );
    expect(nextSpark(working, { state: "listening" })).toBe(working);
    expect(nextSpark(working, { state: "no_speech" })).toBe(working);
  });

  it("points at the corner of the thing Juvo is about to act on", () => {
    expect(sparkTarget(scene(300, 200))).toEqual({ x: 300, y: 200 });
    // Windows reports physical pixels and the window may not start at 0.
    expect(sparkTarget({ ...scene(300, 200), origin: { x: 100, y: 0 }, scale: 2 })).toEqual({
      x: 100,
      y: 100,
    });
    expect(sparkTarget({ items: [], origin: { x: 0, y: 0 }, scale: 1 })).toBeNull();
  });

  it("flies only while it is out, and stays put when a scene has no halo", () => {
    expect(moveSpark(hiddenSpark, scene(1, 2))).toBe(hiddenSpark);
    const out = moveSpark(after({ state: "thinking", request: "r" }), scene(300, 200));
    expect(out.at).toEqual({ x: 300, y: 200 });
    expect(moveSpark(out, { items: [], origin: { x: 0, y: 0 }, scale: 1 })).toBe(out);
  });

  it("draws its state, place and levels", () => {
    const node = document.createElement("div");
    renderSpark(node, after({ state: "listening" }, { state: "level", level: 0.5 }));
    expect(node.dataset.state).toBe("listening");
    expect(node.dataset.home).toBe("true");
    expect(node.style.getPropertyValue("--level")).toBe("0.50");
    expect(node.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
    const shape = node.firstElementChild;
    renderSpark(node, moveSpark(after({ state: "thinking", request: "r" }), scene(300, 200)));
    expect(node.firstElementChild).toBe(shape);
    expect(node.dataset.home).toBe("false");
    expect(node.style.left).toBe("300px");
    expect(node.style.top).toBe("200px");
    renderSpark(node, hiddenSpark);
    expect(node.style.left).toBe("");
  });

  it("rests beside the pointer, rides with it, and flies off to a target", () => {
    const mouse = { x: 500, y: 300 };
    const beside = { x: 500 + SPARK_BESIDE.x, y: 300 + SPARK_BESIDE.y };
    // Nothing going on: resting next to the pointer, not on it.
    expect(sparkPlace(hiddenSpark, mouse)).toEqual({ at: beside, state: "resting", riding: true });
    // Listening and thinking stay with the pointer.
    expect(sparkPlace(after({ state: "listening" }), mouse)).toMatchObject({
      at: beside,
      state: "listening",
      riding: true,
    });
    // Acting: it leaves the pointer for the target.
    const out = moveSpark(after({ state: "thinking", request: "r" }), scene(300, 200));
    expect(sparkPlace(out, mouse)).toEqual({
      at: { x: 300, y: 200 },
      state: "thinking",
      riding: false,
    });
    // When it is over, it comes back to the pointer.
    expect(sparkPlace(nextSpark(out, { state: "gone" }), mouse).at).toEqual(beside);
    // Riding switched off, or the pointer elsewhere: the old ways.
    expect(sparkPlace(hiddenSpark, null)).toEqual({ at: null, state: "hidden", riding: false });

    const node = document.createElement("div");
    renderSpark(node, hiddenSpark, mouse);
    expect(node.dataset.state).toBe("resting");
    expect(node.dataset.riding).toBe("true");
    expect(node.style.left).toBe(`${String(beside.x)}px`);
    renderSpark(node, hiddenSpark, null);
    expect(node.dataset.state).toBe("hidden");
    expect(node.style.left).toBe("");
  });
});
