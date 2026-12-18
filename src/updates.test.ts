import { describe, expect, it, vi } from "vitest";
import { renderUpdates, updateLine, type UpdateView } from "./updates";

const base: UpdateView = {
  status: { current: "0.1.0", daily: false, newer: null },
  checking: false,
  found: null,
};

function draw(view: UpdateView) {
  const root = document.createElement("div");
  const actions = { check: vi.fn(), setDaily: vi.fn<(on: boolean) => void>(), open: vi.fn() };
  renderUpdates(root, view, actions);
  const labels = (): string[] => [...root.querySelectorAll("button")].map((b) => b.textContent);
  const press = (label: string): void => {
    [...root.querySelectorAll("button")].find((b) => b.textContent === label)?.click();
  };
  return { root, actions, labels, press };
}

describe("updates", () => {
  it("says where things stand", () => {
    expect(updateLine(base)).toBe("You have Juvo 0.1.0.");
    expect(updateLine({ ...base, checking: true })).toBe("Checking…");
    expect(updateLine({ ...base, found: { state: "current" } })).toContain("newest Juvo");
    expect(updateLine({ ...base, found: { state: "none" } })).toContain("no release yet");
    expect(updateLine({ ...base, found: { state: "failed" } })).toContain("Could not check");
    expect(updateLine({ ...base, found: { state: "newer", version: "0.2.0" } })).toBe(
      "Juvo 0.2.0 is out. You have 0.1.0.",
    );
    // Found by an earlier daily check.
    expect(updateLine({ ...base, status: { ...base.status, newer: "0.3.0" } })).toContain("0.3.0");
  });

  it("checks only when asked, and the daily check starts off", () => {
    const { root, actions, labels, press } = draw(base);
    expect(root.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked).toBe(false);
    expect(labels()).toEqual(["Check for an update"]);
    press("Check for an update");
    expect(actions.check).toHaveBeenCalledOnce();
    const box = root.querySelector<HTMLInputElement>('input[type="checkbox"]');
    if (box) {
      box.checked = true;
      box.dispatchEvent(new Event("change"));
    }
    expect(actions.setDaily).toHaveBeenCalledWith(true);
    expect(root.textContent).toContain("sends nothing about you");
  });

  it("offers the releases page when a newer version exists", () => {
    const { actions, press } = draw({ ...base, found: { state: "newer", version: "0.2.0" } });
    press("Get the new version");
    expect(actions.open).toHaveBeenCalledOnce();
  });

  it("cannot be asked twice at once", () => {
    const { root } = draw({ ...base, checking: true });
    const check = [...root.querySelectorAll("button")].find(
      (b) => b.textContent === "Check for an update",
    );
    expect(check?.disabled).toBe(true);
  });
});
