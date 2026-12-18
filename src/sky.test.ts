import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { renderSky } from "./sky";

const css = readFileSync(resolve(process.cwd(), "src/styles.css"), "utf8");

describe("the sky", () => {
  it("is decoration: hidden from screen readers, with no text in it", () => {
    const sky = renderSky();
    expect(sky.getAttribute("aria-hidden")).toBe("true");
    expect(sky.textContent).toBe("");
    const pictures = [...sky.querySelectorAll("img")];
    expect(pictures.length).toBeGreaterThan(1);
    expect(pictures.every((img) => img.alt === "")).toBe(true);
  });

  it("has sun, clouds, sea with waves, boats, and a beach with palms and a lounger", () => {
    const sky = renderSky();
    expect(sky.querySelector(".juvo-sky-sun")).not.toBeNull();
    expect(sky.querySelectorAll(".juvo-sky-cloud")).toHaveLength(5);
    expect(sky.querySelectorAll(".juvo-sky-sea svg.juvo-sky-wave")).toHaveLength(3);
    expect(sky.querySelector(".juvo-sky-sea .juvo-sky-glitter")).not.toBeNull();
    expect(sky.querySelector(".juvo-sky-sand .juvo-sky-foam")).not.toBeNull();
    expect(sky.querySelectorAll(".juvo-sky-palm")).toHaveLength(3);
    for (const name of ["lounger", "sailboat", "paddler", "birds"]) {
      expect(sky.querySelector(`img[src="/scene/${name}.svg"]`)).not.toBeNull();
    }
    // Each wave line has eight waves across the sea.
    const d = sky.querySelector("svg.juvo-sky-wave path")?.getAttribute("d") ?? "";
    expect(d.match(/q50/g)).toHaveLength(8);
  });
});

describe("the scene's cost", () => {
  it("is a still picture: nothing in it is animated", () => {
    const scene = css.slice(css.indexOf("/* ---- The scene behind everything"));
    expect(scene).not.toMatch(/animation|@keyframes|transition/);
  });
});

describe("the glass over the scene", () => {
  it("lets the scene show through, but never fully", () => {
    const glass = /--juvo-glass:\s*rgb\(255 255 255 \/ (\d+)%\)/.exec(css);
    expect(glass).not.toBeNull();
    const alpha = Number(glass?.[1]);
    expect(alpha).toBeGreaterThanOrEqual(10);
    expect(alpha).toBeLessThanOrEqual(30);
    expect(css).toContain("-webkit-backdrop-filter");
  });

  it("hides whatever is marked hidden, whatever its own display", () => {
    // `.juvo-activity { display: flex }` once showed the activity log on every tab.
    expect(css).toMatch(/\[hidden\]\s*\{\s*display:\s*none\s*!important;?\s*\}/);
  });
});
