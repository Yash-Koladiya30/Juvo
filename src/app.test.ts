import { describe, expect, it } from "vitest";
import { renderShell } from "./app";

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
