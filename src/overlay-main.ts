import { listen } from "@tauri-apps/api/event";
import type { TaskUpdate } from "./bar";
import { idleRibbon, nextRibbon, renderRibbon, renderScene, type OverlayScene } from "./overlay";

/** How long a filled ribbon stays before it goes away. */
const RIBBON_LINGER_MS = 1200;

async function start(): Promise<void> {
  const marks = document.getElementById("marks");
  const bar = document.getElementById("ribbon");
  if (!marks || !bar) return;
  await listen<OverlayScene>("overlay", (event) => {
    renderScene(marks, event.payload);
  });
  let ribbon = idleRibbon;
  let hide: number | undefined;
  await listen<TaskUpdate>("task", (event) => {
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
