import { listen } from "@tauri-apps/api/event";
import type { TaskUpdate } from "./bar";
import type { ListeningUpdate } from "./listening";
import { idleRibbon, nextRibbon, renderRibbon, renderScene, type OverlayScene } from "./overlay";
import {
  hiddenSpark,
  moveSpark,
  nextSpark,
  renderSpark,
  SPARK_LINGER_MS,
  type SparkUpdate,
} from "./spark";

/** How long a filled ribbon stays before it goes away. */
const RIBBON_LINGER_MS = 1200;

async function start(): Promise<void> {
  const marks = document.getElementById("marks");
  const bar = document.getElementById("ribbon");
  const pointer = document.getElementById("spark");
  if (!marks || !bar || !pointer) return;

  let spark = hiddenSpark;
  let leave: number | undefined;
  let countdown: number | undefined;
  const feed = (update: SparkUpdate): void => {
    spark = nextSpark(spark, update);
    renderSpark(pointer, spark);
    window.clearTimeout(leave);
    if (spark.state === "done" || spark.state === "problem") {
      leave = window.setTimeout(() => {
        feed({ state: "gone" });
      }, SPARK_LINGER_MS);
    }
    // One timer runs the ring down while Juvo waits for an answer.
    if (spark.state === "asking" && countdown === undefined) {
      countdown = window.setInterval(() => {
        feed({ state: "tick" });
      }, 1000);
    } else if (spark.state !== "asking" && countdown !== undefined) {
      window.clearInterval(countdown);
      countdown = undefined;
    }
  };
  renderSpark(pointer, spark);

  await listen<OverlayScene>("overlay", (event) => {
    renderScene(marks, event.payload);
    spark = moveSpark(spark, event.payload);
    renderSpark(pointer, spark);
  });
  await listen<ListeningUpdate>("listening", (event) => {
    feed(event.payload);
  });
  let ribbon = idleRibbon;
  let hide: number | undefined;
  await listen<TaskUpdate>("task", (event) => {
    feed(event.payload);
    ribbon = nextRibbon(ribbon, event.payload);
    renderRibbon(bar, ribbon);
    window.clearTimeout(hide);
    if (ribbon.done) {
      hide = window.setTimeout(() => {
        ribbon = idleRibbon;
        renderRibbon(bar, ribbon);
      }, RIBBON_LINGER_MS);
    }
  });
}

void start();
