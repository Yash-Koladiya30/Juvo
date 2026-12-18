import { describe, expect, it } from "vitest";
import { renderShell, renderTabs } from "./app";

describe("renderShell", () => {
  it("shows the app name and version", () => {
    const root = document.createElement("main");
    renderShell(root, { name: "Juvo", version: "1.2.3" });
    expect(root.querySelector("h1")?.textContent).toBe("Juvo");
    expect(root.textContent).toContain("v1.2.3");
  });

  it("replaces previous content", () => {
    const root = document.createElement("main");
    root.textContent = "old";
    renderShell(root, { name: "Juvo", version: "0.1.0" });
    expect(root.textContent).not.toContain("old");
  });
});

describe("the scene behind the app", () => {
  it("is put behind the app once, however often the shell is drawn", () => {
    const page = document.createElement("div");
    const root = document.createElement("main");
    page.append(root);
    const sky = renderShell(root, { name: "Juvo", version: "0.1.0" }, 12);
    renderShell(root, { name: "Juvo", version: "0.1.0" }, 12);
    expect(page.querySelectorAll(".juvo-sky")).toHaveLength(1);
    expect(page.firstElementChild?.className).toBe("juvo-sky");
    expect(root.querySelector(".juvo-sky")).toBeNull();
    expect(sky.dataset.phase).toBe("day");
  });
});

describe("renderTabs", () => {
  it("marks the selected tab and reports clicks", () => {
    const root = document.createElement("nav");
    const picked: string[] = [];
    renderTabs(root, ["Juvo", "Activity"], "Juvo", (tab) => picked.push(tab));
    const tabs = [...root.querySelectorAll("[role=tab]")];
    expect(tabs.map((t) => t.getAttribute("aria-selected"))).toEqual(["true", "false"]);
    (tabs[1] as HTMLButtonElement).click();
    expect(picked).toEqual(["Activity"]);
  });
});
