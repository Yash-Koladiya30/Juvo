import { describe, expect, it } from "vitest";
import { renderSky, setSky, skyPhase } from "./sky";

describe("the sky", () => {
  it("follows the time of day", () => {
    expect([0, 4].map(skyPhase)).toEqual(["night", "night"]);
    expect([5, 7].map(skyPhase)).toEqual(["dawn", "dawn"]);
    expect([8, 12, 16].map(skyPhase)).toEqual(["day", "day", "day"]);
    expect([17, 19].map(skyPhase)).toEqual(["dusk", "dusk"]);
    expect([20, 23].map(skyPhase)).toEqual(["night", "night"]);
  });

  it("is decoration: hidden from screen readers, with the words on top", () => {
    const title = document.createElement("h1");
    title.textContent = "Juvo";
    const sky = renderSky(12, title);
    expect(sky.dataset.phase).toBe("day");
    expect(sky.querySelector(".juvo-sky-art")?.getAttribute("aria-hidden")).toBe("true");
    expect(sky.querySelector(".juvo-sky-art h1")).toBeNull();
    expect(sky.querySelector(".juvo-sky-words h1")?.textContent).toBe("Juvo");
    expect(sky.querySelector("img")?.alt).toBe("");
  });

  it("has sun, three clouds, two lines of waves and sand", () => {
    const sky = renderSky(12);
    expect(sky.querySelectorAll(".juvo-sky-cloud")).toHaveLength(3);
    expect(sky.querySelectorAll("svg.juvo-sky-wave")).toHaveLength(2);
    expect(sky.querySelector(".juvo-sky-sun")).not.toBeNull();
    expect(sky.querySelector(".juvo-sky-sand")).not.toBeNull();
    // Each wave line ends where it began, so it can slide and repeat.
    const d = sky.querySelector("svg.juvo-sky-wave path")?.getAttribute("d") ?? "";
    expect(d.match(/q50/g)).toHaveLength(8);
  });

  it("changes phase in place", () => {
    const sky = renderSky(12);
    setSky(sky, 22);
    expect(sky.dataset.phase).toBe("night");
  });
});
