/**
 * The living scene behind the whole window: a sky at sunset, the sun low
 * over the sea with its light on the water, drifting clouds, a sea with
 * three lines of waves, and sand with the water lapping at it; the mascot
 * floats above the water. It is always the same warm evening, never dark.
 * It is decoration only: hidden from screen readers, never in the way of a
 * click, and still when the system asks for reduced motion.
 */

function layer(className: string, ...children: Element[]): HTMLElement {
  const node = document.createElement("div");
  node.className = className;
  node.append(...children);
  return node;
}

/** One line of eight waves, so it can slide by one wave and repeat. */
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

/** Builds the scene. Put it behind everything else. */
export function renderSky(): HTMLElement {
  const mascot = document.createElement("img");
  mascot.className = "juvo-sky-mascot";
  mascot.src = "/juvo.png";
  mascot.alt = "";
  const sky = layer(
    "juvo-sky",
    layer("juvo-sky-sun"),
    layer("juvo-sky-haze"),
    ...["a", "b", "c", "d", "e"].map((c) => layer(`juvo-sky-cloud juvo-sky-cloud-${c}`)),
    layer(
      "juvo-sky-sea",
      layer("juvo-sky-glitter"),
      waves("juvo-sky-wave juvo-sky-wave-far", 14),
      waves("juvo-sky-wave juvo-sky-wave-mid", 12),
      waves("juvo-sky-wave juvo-sky-wave-near", 10),
    ),
    layer("juvo-sky-sand", layer("juvo-sky-foam")),
    mascot,
  );
  sky.setAttribute("aria-hidden", "true");
  return sky;
}
