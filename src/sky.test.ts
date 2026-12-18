import { describe, expect, it } from "vitest";
import { renderSky, setSky, skyPhase } from "./sky";

describe("the sky", () => {
  it("follows the time of day and is never dark", () => {
    expect([5, 8].map(skyPhase)).toEqual(["dawn", "dawn"]);
    expect([9, 12, 16].map(skyPhase)).toEqual(["day", "day", "day"]);
    expect([17, 20, 23, 0, 4].map(skyPhase)).toEqual(["dusk", "dusk", "dusk", "dusk", "dusk"]);
  });

  it("is decoration: hidden from screen readers, with no text in it", () => {
    const sky = renderSky(12);
    expect(sky.dataset.phase).toBe("day");
    expect(sky.getAttribute("aria-hidden")).toBe("true");
    expect(sky.textContent).toBe("");
    expect(sky.querySelector("img")?.alt).toBe("");
  });

  it("has sun, five clouds, sea with glitter and three lines of waves, and sand with foam", () => {
    const sky = renderSky(12);
    expect(sky.querySelector(".juvo-sky-sun")).not.toBeNull();
    expect(sky.querySelectorAll(".juvo-sky-cloud")).toHaveLength(5);
    expect(sky.querySelectorAll(".juvo-sky-sea svg.juvo-sky-wave")).toHaveLength(3);
    expect(sky.querySelector(".juvo-sky-sea .juvo-sky-glitter")).not.toBeNull();
    expect(sky.querySelector(".juvo-sky-sand .juvo-sky-foam")).not.toBeNull();
    // Each wave line has eight waves, so sliding by one of them repeats.
    const d = sky.querySelector("svg.juvo-sky-wave path")?.getAttribute("d") ?? "";
    expect(d.match(/q50/g)).toHaveLength(8);
  });

  it("changes phase in place", () => {
    const sky = renderSky(12);
    setSky(sky, 22);
    expect(sky.dataset.phase).toBe("dusk");
  });
});
