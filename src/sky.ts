/**
 * The scene behind the whole window: a blue sky that warms to sunset
 * colours only near the horizon, the sun setting into the sea with its
 * light on the water, clouds and gulls, a sea with three lines of waves, a
 * sailboat and someone on a paddle board, and a beach with coconut palms
 * and a lounger under an umbrella; the mascot floats above the water.
 * It is always the same warm evening, never dark, and a still picture, so
 * it costs nothing while Juvo waits. It is decoration only: hidden from
 * screen readers and never in the way of a click.
 */

function layer(className: string, ...children: Element[]): HTMLElement {
  const node = document.createElement("div");
  node.className = className;
  node.append(...children);
  return node;
}

/** A drawing from `public/scene`, as decoration with no text. */
function picture(className: string, name: string): HTMLImageElement {
  const img = document.createElement("img");
  img.className = className;
  img.src = `/scene/${name}.svg`;
  img.alt = "";
  img.decoding = "async";
  return img;
}

/** One line of eight waves across the sea. */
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
    picture("juvo-sky-birds", "birds"),
    layer(
      "juvo-sky-sea",
      layer("juvo-sky-glitter"),
      waves("juvo-sky-wave juvo-sky-wave-far", 14),
      waves("juvo-sky-wave juvo-sky-wave-mid", 12),
      waves("juvo-sky-wave juvo-sky-wave-near", 10),
    ),
    picture("juvo-sky-boat", "sailboat"),
    picture("juvo-sky-paddler", "paddler"),
    layer("juvo-sky-sand", layer("juvo-sky-foam")),
    picture("juvo-sky-lounger", "lounger"),
    picture("juvo-sky-palm juvo-sky-palm-a", "palm"),
    picture("juvo-sky-palm juvo-sky-palm-b", "palm"),
    picture("juvo-sky-palm juvo-sky-palm-c", "palm"),
    mascot,
  );
  sky.setAttribute("aria-hidden", "true");
  return sky;
}
