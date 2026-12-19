import { describe as suite, expect, it, vi } from "vitest";
import {
  appsIn,
  describe,
  emptyActivity,
  matches,
  noFilter,
  renderActivity,
  resultKind,
  type ActivityActions,
  type ActivityEntry,
  type ActivityView,
} from "./activity";

function entry(over: Partial<ActivityEntry>): ActivityEntry {
  return {
    at_ms: 1_700_000_000_000,
    app: "Mail",
    mode: "assist",
    action: "click",
    shortcut: null,
    opened: null,
    target_role: "button",
    target_label: "Send",
    via: "accessibility",
    result: "done",
    ...over,
  };
}

const entries: ActivityEntry[] = [
  entry({ result: "confirmed" }),
  entry({ action: "type", target_role: "textfield", target_label: "Subject" }),
  entry({ action: "open", app: null, target_role: null, target_label: null, opened: "Calculator" }),
  entry({ action: "key", app: "Notes", shortcut: "ctrl+s", target_role: null, target_label: null }),
  entry({
    app: "Notes",
    target_label: "Delete",
    result: { denied: { reason: "outside the chosen app" } },
  }),
  entry({
    action: "click",
    target_label: null,
    target_role: null,
    result: { failed: { reason: "the button was gone" } },
  }),
];

function actions(): ActivityActions {
  return { setFilter: vi.fn(), exportAll: vi.fn(), askDelete: vi.fn(), answerDelete: vi.fn() };
}

suite("activity entries", () => {
  it("are described in plain words, without content", () => {
    expect(entries.map(describe)).toEqual([
      "Clicked button “Send”",
      "Typed into textfield “Subject”",
      "Opened Calculator",
      "Pressed ctrl+s",
      "Clicked button “Delete”",
      "Clicked",
    ]);
    expect(describe(entry({ action: "key", shortcut: null }))).toBe("Pressed a key");
    expect(describe(entry({ action: "quit", opened: "Calculator" }))).toBe(
      "Asked Calculator to quit",
    );
  });

  it("are filtered by result, app and text", () => {
    const shown = (filter: Partial<typeof noFilter>) =>
      entries.filter((e) => matches(e, { ...noFilter, ...filter })).length;
    expect(shown({})).toBe(6);
    expect(shown({ result: "denied" })).toBe(1);
    expect(shown({ result: "confirmed" })).toBe(1);
    expect(shown({ app: "Notes" })).toBe(2);
    expect(shown({ text: "  SEND " })).toBe(1);
    expect(shown({ text: "chosen app" })).toBe(1);
    expect(shown({ text: "notes", result: "done" })).toBe(1);
    expect(shown({ text: "nothing like this" })).toBe(0);
  });

  it("list their apps once, sorted", () => {
    expect(appsIn(entries)).toEqual(["Mail", "Notes"]);
    expect(resultKind({ failed: { reason: "x" } })).toBe("failed");
  });
});

suite("renderActivity", () => {
  const when = (ms: number) => `t${String(ms / 1e12)}`;
  const view = (over: Partial<ActivityView> = {}): ActivityView => ({
    ...emptyActivity,
    entries,
    ...over,
  });

  it("lists entries with their result and reason", () => {
    const root = document.createElement("section");
    renderActivity(root, view(), actions(), when);
    const rows = [...root.querySelectorAll("tbody tr")];
    expect(rows.length).toBe(6);
    expect(rows[0]?.textContent).toBe("t1.7MailClicked button “Send”Done after asking");
    expect(rows[4]?.querySelector("td:last-child")?.textContent).toBe(
      "Not allowed: outside the chosen app",
    );
    expect(root.querySelector("[role=status]")?.textContent).toBe("6 of 6 shown");
    expect(root.querySelectorAll("th[scope=col]").length).toBe(4);
  });

  it("says so when the log is empty and disables Delete", () => {
    const root = document.createElement("section");
    renderActivity(root, emptyActivity, actions(), when);
    expect(root.querySelector("[role=status]")?.textContent).toContain("Nothing yet");
    expect(root.querySelector<HTMLTableElement>("table")?.hidden).toBe(true);
    const remove = [...root.querySelectorAll("button")].find((b) => b.textContent === "Delete all");
    expect(remove?.disabled).toBe(true);
  });

  it("reports filter changes and keeps the search box in focus", () => {
    const root = document.createElement("section");
    document.body.append(root);
    const act = actions();
    renderActivity(root, view(), act, when);
    const search = root.querySelector<HTMLInputElement>("#juvo-activity-search");
    if (!search) throw new Error("no search box");
    search.focus();
    search.value = "send";
    search.dispatchEvent(new Event("input"));
    expect(act.setFilter).toHaveBeenCalledWith({ ...noFilter, text: "send" });
    renderActivity(root, view({ filter: { ...noFilter, text: "send" } }), act, when);
    expect(document.activeElement?.id).toBe("juvo-activity-search");
    expect(root.querySelectorAll("tbody tr").length).toBe(1);
    const result = root.querySelector<HTMLSelectElement>("#juvo-activity-result");
    if (!result) throw new Error("no result filter");
    result.value = "failed";
    result.dispatchEvent(new Event("change"));
    expect(act.setFilter).toHaveBeenLastCalledWith({ ...noFilter, text: "send", result: "failed" });
    root.remove();
  });

  it("asks before deleting everything", () => {
    const root = document.createElement("section");
    const act = actions();
    renderActivity(root, view(), act, when);
    const press = (label: string) =>
      [...root.querySelectorAll("button")].find((b) => b.textContent === label)?.click();
    press("Delete all");
    expect(act.askDelete).toHaveBeenCalledOnce();
    expect(act.answerDelete).not.toHaveBeenCalled();
    renderActivity(root, view({ confirmingDelete: true }), act, when);
    expect(root.textContent).toContain("Delete the whole log?");
    press("Keep");
    press("Delete");
    expect(vi.mocked(act.answerDelete).mock.calls).toEqual([[false], [true]]);
  });

  it("shows where an export went", () => {
    const root = document.createElement("section");
    const act = actions();
    renderActivity(root, view({ notice: "Saved to Downloads/juvo-activity.json" }), act, when);
    expect(root.querySelector(".juvo-activity-notice")?.textContent).toContain("Saved to");
    [...root.querySelectorAll("button")].find((b) => b.textContent === "Export")?.click();
    expect(act.exportAll).toHaveBeenCalledOnce();
  });
});
