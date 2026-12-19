/**
 * The activity log viewer: what Juvo did, newest first, with search,
 * filters, export and delete. Entries never hold screen content, typed
 * text or audio.
 */

/** Mirrors `AuditResult` in `juvo-core`. */
export type ActivityResult =
  | "done"
  | "confirmed"
  | "cancelled"
  | { denied: { reason: string } }
  | { failed: { reason: string } };

/** Mirrors `AuditEntry` in `juvo-core`. */
export interface ActivityEntry {
  at_ms: number;
  app: string | null;
  mode: string;
  action: string;
  shortcut: string | null;
  opened: string | null;
  target_role: string | null;
  target_label: string | null;
  via: string | null;
  result: ActivityResult;
}

export type ResultKind = "done" | "confirmed" | "cancelled" | "denied" | "failed";

export const RESULT_LABELS: Record<ResultKind, string> = {
  done: "Done",
  confirmed: "Done after asking",
  cancelled: "You said no",
  denied: "Not allowed",
  failed: "Did not work",
};

export function resultKind(result: ActivityResult): ResultKind {
  if (typeof result === "string") return result;
  return "denied" in result ? "denied" : "failed";
}

function reason(result: ActivityResult): string | null {
  if (typeof result === "string") return null;
  return "denied" in result ? result.denied.reason : result.failed.reason;
}

/** One plain sentence for what happened. */
export function describe(entry: ActivityEntry): string {
  const target =
    entry.target_label && entry.target_role
      ? `${entry.target_role} “${entry.target_label}”`
      : (entry.target_label ?? entry.target_role);
  const on = (verb: string, bare: string) => (target ? `${verb} ${target}` : bare);
  switch (entry.action) {
    case "click":
      return on("Clicked", "Clicked");
    case "type":
      return on("Typed into", "Typed");
    case "key":
      return entry.shortcut ? `Pressed ${entry.shortcut}` : "Pressed a key";
    case "scroll":
      return on("Scrolled", "Scrolled");
    case "open":
      return entry.opened ? `Opened ${entry.opened}` : "Opened an app";
    case "quit":
      return entry.opened ? `Asked ${entry.opened} to quit` : "Asked an app to quit";
    case "wait":
      return "Waited";
    case "say":
      return "Told you something";
    case "done":
      return "Finished the task";
    default:
      return entry.action;
  }
}

export interface ActivityFilter {
  text: string;
  result: ResultKind | "all";
  app: string;
}

export const noFilter: ActivityFilter = { text: "", result: "all", app: "" };

export function matches(entry: ActivityEntry, filter: ActivityFilter): boolean {
  if (filter.result !== "all" && resultKind(entry.result) !== filter.result) return false;
  if (filter.app !== "" && entry.app !== filter.app) return false;
  const needle = filter.text.trim().toLowerCase();
  if (needle === "") return true;
  const hay = [describe(entry), entry.app ?? "", reason(entry.result) ?? "", entry.mode]
    .join(" ")
    .toLowerCase();
  return hay.includes(needle);
}

/** The apps that appear in the log, sorted. */
export function appsIn(entries: ActivityEntry[]): string[] {
  return [...new Set(entries.flatMap((e) => (e.app ? [e.app] : [])))].sort();
}

export interface ActivityView {
  entries: ActivityEntry[];
  filter: ActivityFilter;
  /** The Delete button was pressed once and waits for a yes. */
  confirmingDelete: boolean;
  /** A short line under the toolbar: where the export went, or a problem. */
  notice: string | null;
}

export const emptyActivity: ActivityView = {
  entries: [],
  filter: noFilter,
  confirmingDelete: false,
  notice: null,
};

export interface ActivityActions {
  setFilter: (filter: ActivityFilter) => void;
  exportAll: () => void;
  /** First press asks; `confirmed` is the answer to that. */
  askDelete: () => void;
  answerDelete: (confirmed: boolean) => void;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className !== "") node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const b = el("button", className, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

function select(
  id: string,
  label: string,
  options: [string, string][],
  value: string,
  onChange: (value: string) => void,
): HTMLSelectElement {
  const node = el("select", "juvo-field");
  node.id = id;
  node.setAttribute("aria-label", label);
  for (const [v, text] of options) {
    const option = el("option", "", text);
    option.value = v;
    node.append(option);
  }
  node.value = value;
  node.addEventListener("change", () => {
    onChange(node.value);
  });
  return node;
}

/**
 * Draws the viewer. `when` turns a time into text (injected so tests do
 * not depend on the machine's time zone).
 */
export function renderActivity(
  root: HTMLElement,
  view: ActivityView,
  actions: ActivityActions,
  when: (ms: number) => string = (ms) => new Date(ms).toLocaleString(),
): void {
  // Typing in the search box must not lose its place when the list redraws.
  const hadFocus = document.activeElement?.id === "juvo-activity-search";
  root.classList.add("juvo-activity");
  const { filter } = view;

  const search = el("input", "juvo-field");
  search.id = "juvo-activity-search";
  search.type = "search";
  search.placeholder = "Search";
  search.setAttribute("aria-label", "Search the activity log");
  search.value = filter.text;
  search.addEventListener("input", () => {
    actions.setFilter({ ...filter, text: search.value });
  });

  const results: [string, string][] = [
    ["all", "All results"],
    ...Object.entries(RESULT_LABELS).map(([k, label]): [string, string] => [k, label]),
  ];
  const resultSelect = select("juvo-activity-result", "Result", results, filter.result, (value) => {
    const kind = value === "all" || value in RESULT_LABELS ? (value as ResultKind | "all") : "all";
    actions.setFilter({ ...filter, result: kind });
  });
  const apps: [string, string][] = [
    ["", "All apps"],
    ...appsIn(view.entries).map((a): [string, string] => [a, a]),
  ];
  const appSelect = select("juvo-activity-app", "App", apps, filter.app, (value) => {
    actions.setFilter({ ...filter, app: value });
  });

  const tools = el("div", "juvo-activity-tools");
  tools.append(search, resultSelect, appSelect, button("Export", "juvo-button", actions.exportAll));
  if (view.confirmingDelete) {
    const ask = el("span", "juvo-activity-ask", "Delete the whole log?");
    tools.append(
      ask,
      button("Delete", "juvo-button juvo-button-danger", () => {
        actions.answerDelete(true);
      }),
      button("Keep", "juvo-button", () => {
        actions.answerDelete(false);
      }),
    );
  } else {
    const remove = button("Delete all", "juvo-button", actions.askDelete);
    remove.disabled = view.entries.length === 0;
    tools.append(remove);
  }

  const shown = view.entries.filter((e) => matches(e, filter));
  const count = el(
    "p",
    "juvo-activity-count",
    view.entries.length === 0
      ? "Nothing yet. What Juvo does on your computer will be listed here."
      : `${String(shown.length)} of ${String(view.entries.length)} shown`,
  );
  count.setAttribute("role", "status");

  const table = el("table", "juvo-activity-table");
  const head = el("tr", "");
  for (const title of ["When", "App", "What Juvo did", "Result"]) {
    const th = el("th", "", title);
    th.scope = "col";
    head.append(th);
  }
  const thead = el("thead", "");
  thead.append(head);
  const body = el("tbody", "");
  for (const entry of shown) {
    const row = el("tr", "");
    const kind = resultKind(entry.result);
    const why = reason(entry.result);
    const result = el("td", "", why ? `${RESULT_LABELS[kind]}: ${why}` : RESULT_LABELS[kind]);
    result.dataset.result = kind;
    row.append(
      el("td", "", when(entry.at_ms)),
      el("td", "", entry.app ?? "–"),
      el("td", "", describe(entry)),
      result,
    );
    body.append(row);
  }
  table.append(thead, body);
  table.hidden = shown.length === 0;

  const nodes: HTMLElement[] = [tools];
  if (view.notice) nodes.push(el("p", "juvo-activity-notice", view.notice));
  nodes.push(count, table);
  root.replaceChildren(...nodes);
  if (hadFocus) {
    search.focus();
    search.setSelectionRange(search.value.length, search.value.length);
  }
}
