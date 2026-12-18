import { describe, expect, it, vi } from "vitest";
import { renderNotes, type Note, type RecentStatus } from "./notes";

const notes: Note[] = [
  { id: 1, text: "my manager is Priya", at_ms: 1 },
  { id: 4, text: "I sign as Yash", at_ms: 2 },
];

function draw(list: Note[], recent?: RecentStatus) {
  const root = document.createElement("div");
  const actions = {
    add: vi.fn<(text: string) => void>(),
    remove: vi.fn<(id: number) => void>(),
    clear: vi.fn(),
    setRecent: vi.fn<(on: boolean) => void>(),
    clearRecent: vi.fn(),
  };
  renderNotes(root, list, actions, recent);
  const press = (label: string): void => {
    const found = [...root.querySelectorAll("button")].find(
      (b) => b.textContent === label || b.getAttribute("aria-label") === label,
    );
    if (!found) throw new Error(`no button "${label}"`);
    found.click();
  };
  return { root, actions, press };
}

describe("what Juvo remembers", () => {
  it("says so when there is nothing, and offers no way to delete nothing", () => {
    const { root } = draw([]);
    expect(root.textContent).toContain("Nothing yet.");
    expect([...root.querySelectorAll("button")].map((b) => b.textContent)).toEqual([
      "Remember this",
    ]);
  });

  it("lists every note and forgets one by name", () => {
    const { root, actions, press } = draw(notes);
    expect([...root.querySelectorAll(".juvo-notes-text")].map((n) => n.textContent)).toEqual([
      "my manager is Priya",
      "I sign as Yash",
    ]);
    press("Forget: I sign as Yash");
    expect(actions.remove).toHaveBeenCalledWith(4);
    press("Forget everything");
    expect(actions.clear).toHaveBeenCalledOnce();
  });

  it("adds a typed note, but not an empty one", () => {
    const { root, actions } = draw(notes);
    const input = root.querySelector<HTMLInputElement>('input[type="text"]');
    const form = root.querySelector("form");
    form?.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(actions.add).not.toHaveBeenCalled();
    if (input) input.value = "  I use British spelling ";
    form?.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(actions.add).toHaveBeenCalledWith("I use British spelling");
  });

  it("lists recent requests newest first, and can forget them or stop keeping them", () => {
    const recent: RecentStatus = {
      on: true,
      items: [
        { text: "open the report", done: true, at_ms: 1 },
        { text: "email it to Priya", done: false, at_ms: 2 },
      ],
    };
    const { root, actions, press } = draw([], recent);
    const rows = [...root.querySelectorAll("section:last-of-type .juvo-setup-row")];
    expect(rows.map((r) => r.textContent)).toEqual([
      "email it to PriyaNot finished",
      "open the reportDone",
    ]);
    press("Forget these requests");
    expect(actions.clearRecent).toHaveBeenCalledOnce();
    const box = root.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(box?.checked).toBe(true);
    if (box) {
      box.checked = false;
      box.dispatchEvent(new Event("change"));
    }
    expect(actions.setRecent).toHaveBeenCalledWith(false);
    expect(root.textContent).toContain("Switching this off forgets them.");
  });

  it("says requests are forgotten when that is switched off", () => {
    const { root } = draw([], { on: false, items: [] });
    expect(root.textContent).toContain("Juvo forgets each request when it is done.");
    expect(root.textContent).not.toContain("Forget these requests");
  });
});
