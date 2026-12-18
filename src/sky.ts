/**
 * The living scene at the top of Juvo's window: sky, sun or moon, drifting
 * clouds, a sea with slow waves and a strip of sand, with the mascot
 * floating in it. It follows the time of day on the user's computer. It is
 * decoration only: everything in it is hidden from screen readers and it
 * stands still when the system asks for reduced motion.
 */

export type SkyPhase = "dawn" | "day" | "dusk" | "night";

/** The scene for an hour of the day (0 to 23). */
export function skyPhase(hour: number): SkyPhase {
  if (hour >= 5 && hour < 8) return "dawn";
  if (hour >= 8 && hour < 17) return "day";
  if (hour >= 17 && hour < 20) return "dusk";
  return "night";
}

function layer(className: string): HTMLElement {
  const node = document.createElement("div");
  node.className = className;
  return node;
}

/** One line of waves, drawn wide enough to slide by one wave and repeat. */
function waves(className: string, height: number): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("class", className);
  svg.setAttribute("viewBox", "0 0 1600 40");
  svg.setAttribute("preserveAspectRatio", "none");
  let d = `M0 ${String(height)}`;
  for (let x = 0; x < 1600; x += 200) {
    d += ` q50 -${String(height)} 100 0 t100 0`;
  }
  d += " V40 H0 Z";
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", d);
  svg.append(path);
  return svg;
}

/**
 * Builds the scene. `words` (the app's name and version line) sit on top
 * of it and stay readable in every phase.
 */
export function renderSky(hour: number, ...words: HTMLElement[]): HTMLElement {
  const sky = document.createElement("header");
  sky.className = "juvo-sky";
  sky.dataset.phase = skyPhase(hour);

  const art = layer("juvo-sky-art");
  art.setAttribute("aria-hidden", "true");
  const mascot = document.createElement("img");
  mascot.className = "juvo-sky-mascot";
  mascot.src = "/juvo.png";
  mascot.alt = "";
  art.append(
    layer("juvo-sky-stars"),
    layer("juvo-sky-sun"),
    layer("juvo-sky-cloud juvo-sky-cloud-a"),
    layer("juvo-sky-cloud juvo-sky-cloud-b"),
    layer("juvo-sky-cloud juvo-sky-cloud-c"),
    waves("juvo-sky-wave juvo-sky-wave-far", 7),
    waves("juvo-sky-wave juvo-sky-wave-near", 10),
    layer("juvo-sky-sand"),
    mascot,
  );

  const text = layer("juvo-sky-words");
  text.append(...words);
  sky.append(art, text);
  return sky;
}

/** Moves an existing scene to the phase for `hour`. */
export function setSky(sky: HTMLElement, hour: number): void {
  sky.dataset.phase = skyPhase(hour);
}
