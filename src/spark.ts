/**
 * The Spark: Juvo's own pointer. It is the glowing dot on the mascot's
 * curl, come loose. It never follows the user's mouse (Juvo does not track
 * it): it appears below the bar when Juvo listens or thinks, flies to each
 * thing Juvo is about to act on, and shows by its shape what Juvo is doing.
 * The bar always says the same in words.
 */
import type { TaskUpdate } from "./bar";
import type { ListeningUpdate } from "./listening";
import type { OverlayScene } from "./overlay";

export type SparkState =
  "hidden" | "listening" | "thinking" | "working" | "asking" | "paused" | "done" | "problem";

export interface Spark {
  state: SparkState;
  /** Where it is, in window pixels; `null` is its home below the bar. */
  at: { x: number; y: number } | null;
  /** How loud the voice is, 0 to 1, while listening. */
  level: number;
  /** While asking: the share of the time to answer that is left, 1 to 0. */
  left: number;
  /** While asking: seconds the user has in all. */
  seconds: number;
}

export const hiddenSpark: Spark = { state: "hidden", at: null, level: 0, left: 1, seconds: 0 };

/** How long "done" or a problem stays before the Spark goes. */
export const SPARK_LINGER_MS = 1400;

export type SparkUpdate = TaskUpdate | ListeningUpdate | { state: "tick" } | { state: "gone" };

/** True while a task owns the Spark, so hearing updates do not hide it. */
function busy(spark: Spark): boolean {
  return ["thinking", "working", "asking", "paused"].includes(spark.state);
}

export function nextSpark(spark: Spark, update: SparkUpdate): Spark {
  switch (update.state) {
    // Hearing.
    case "listening":
      return busy(spark) ? spark : { ...hiddenSpark, state: "listening" };
    case "level":
      return spark.state === "listening" ? { ...spark, level: update.level } : spark;
    case "heard":
    case "said":
      // What was said becomes a task in a moment; wait where it is.
      return spark.state === "listening" ? { ...spark, state: "thinking", level: 0 } : spark;
    case "no_speech":
    case "cancelled":
    case "failed":
      return spark.state === "listening" ? hiddenSpark : spark;
    // Working.
    case "thinking":
      return { ...hiddenSpark, state: "thinking" };
    case "step":
      return spark.state === "hidden" ? spark : { ...spark, state: "working" };
    case "confirm":
      return { ...spark, state: "asking", left: 1, seconds: Math.max(1, update.seconds) };
    case "tick":
      return spark.state === "asking"
        ? { ...spark, left: Math.max(0, spark.left - 1 / spark.seconds) }
        : spark;
    case "confirm_closed":
      return spark.state === "asking" ? { ...spark, state: "working", left: 1 } : spark;
    case "paused":
      return spark.state === "hidden" ? spark : { ...spark, state: "paused" };
    case "resumed":
      return spark.state === "paused" ? { ...spark, state: "working" } : spark;
    case "finished":
      return spark.state === "hidden" ? spark : { ...spark, state: "done" };
    case "gave_up":
      return spark.state === "hidden" ? spark : { ...spark, state: "problem" };
    case "stopped":
    case "gone":
      return hiddenSpark;
    default:
      return spark;
  }
}

/**
 * Where the Spark points for a scene: the top-left corner of the first
 * halo, so it never covers what Juvo is about to press. `null` when the
 * scene has no halo (it then stays where it was).
 */
export function sparkTarget(scene: OverlayScene): { x: number; y: number } | null {
  const scale = scene.scale > 0 ? scene.scale : 1;
  for (const item of scene.items) {
    if (item.kind === "halo") {
      return {
        x: (item.rect.x - scene.origin.x) / scale,
        y: (item.rect.y - scene.origin.y) / scale,
      };
    }
  }
  return null;
}

export function moveSpark(spark: Spark, scene: OverlayScene): Spark {
  const at = sparkTarget(scene);
  return at && spark.state !== "hidden" ? { ...spark, at } : spark;
}

const SHAPE = `
<svg viewBox="0 0 40 40" width="40" height="40" aria-hidden="true">
  <circle class="juvo-spark-ring" cx="13" cy="13" r="11.5" pathLength="1"/>
  <path class="juvo-spark-curl" d="M13 13 C 22 9, 31 15, 30 24 C 29 31, 21 33, 19 27 C 18 23, 23 22, 24 25"/>
  <circle class="juvo-spark-dot" cx="13" cy="13" r="6.5"/>
  <circle class="juvo-spark-shine" cx="11" cy="11" r="2"/>
  <path class="juvo-spark-tick" d="M9.6 13.2 l2.4 2.5 l4.6 -5"/>
  <path class="juvo-spark-bars" d="M11 10 v6 M15 10 v6"/>
</svg>`;

/** Draws the Spark into its element, updating in place. */
export function renderSpark(node: HTMLElement, spark: Spark): void {
  if (!node.firstElementChild) node.innerHTML = SHAPE;
  node.dataset.state = spark.state;
  node.dataset.home = String(spark.at === null);
  if (spark.at) {
    node.style.left = `${spark.at.x.toFixed(1)}px`;
    node.style.top = `${spark.at.y.toFixed(1)}px`;
  } else {
    node.style.removeProperty("left");
    node.style.removeProperty("top");
  }
  node.style.setProperty("--level", spark.level.toFixed(2));
  node.style.setProperty("--left", spark.left.toFixed(3));
}
