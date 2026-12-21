/** Every shape of the Spark, side by side, drawn by the app's own code. */
import "@fontsource/jost/500.css";
import { hiddenSpark, renderSpark, type SparkState } from "../../src/spark";

const SHAPES: readonly { state: SparkState; label: string }[] = [
  { state: "hidden", label: "Resting" },
  { state: "listening", label: "Listening" },
  { state: "thinking", label: "Thinking" },
  { state: "working", label: "Working" },
  { state: "asking", label: "Asking" },
  { state: "paused", label: "Paused" },
  { state: "done", label: "Done" },
  { state: "problem", label: "Stuck" },
];

const sheet = document.getElementById("sheet");
for (const shape of SHAPES) {
  const figure = document.createElement("figure");
  const spark = document.createElement("div");
  spark.id = "spark";
  // Beside a pointer it rests; with no pointer a hidden Spark is not drawn.
  const beside = shape.state === "hidden" ? { x: 0, y: 0 } : null;
  renderSpark(spark, { ...hiddenSpark, state: shape.state, level: 0.8 }, beside);
  const caption = document.createElement("figcaption");
  caption.textContent = shape.label;
  figure.append(spark, caption);
  sheet?.append(figure);
}
window.setTimeout(() => {
  window.juvoShotReady = true;
}, 600);
