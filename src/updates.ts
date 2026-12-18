/**
 * Is there a newer Juvo? A button, and an optional check once a day.
 * Juvo only says so and opens the releases page; it installs nothing.
 */

/** Mirrors `UpdateStatus` in the app. */
export interface UpdateStatus {
  current: string;
  daily: boolean;
  /** A newer version the last check found, if any. */
  newer: string | null;
}

/** Mirrors `Found` in the app. */
export type UpdateFound =
  | { state: "current" }
  | { state: "newer"; version: string }
  | { state: "none" }
  | { state: "failed" };

export interface UpdateView {
  status: UpdateStatus;
  checking: boolean;
  /** What the check that was just run found. */
  found: UpdateFound | null;
}

export interface UpdateActions {
  check: () => void;
  setDaily: (on: boolean) => void;
  open: () => void;
}

/** One line that says where things stand. */
export function updateLine(view: UpdateView): string {
  if (view.checking) return "Checking…";
  const newer = view.found?.state === "newer" ? view.found.version : view.status.newer;
  if (newer) return `Juvo ${newer} is out. You have ${view.status.current}.`;
  switch (view.found?.state) {
    case "current":
      return `You have the newest Juvo (${view.status.current}).`;
    case "none":
      return "Juvo has no release yet. You have a test build.";
    case "failed":
      return "Could not check. Are you online?";
    default:
      return `You have Juvo ${view.status.current}.`;
  }
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(label: string, onClick: () => void, primary = false): HTMLButtonElement {
  const node = el("button", primary ? "juvo-button juvo-button-primary" : "juvo-button", label);
  node.type = "button";
  node.addEventListener("click", onClick);
  return node;
}

export function renderUpdates(root: HTMLElement, view: UpdateView, actions: UpdateActions): void {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Updates"));
  const line = el("p", "juvo-tryout-line", updateLine(view));
  line.setAttribute("role", "status");
  section.append(line);

  const buttons = el("div", "juvo-setup-buttons");
  const newer = view.found?.state === "newer" || view.status.newer !== null;
  if (newer) buttons.append(button("Get the new version", actions.open, true));
  const check = button("Check for an update", actions.check);
  check.disabled = view.checking;
  buttons.append(check);
  const label = el("label", "juvo-setup-check");
  const box = el("input", "");
  box.type = "checkbox";
  box.checked = view.status.daily;
  box.addEventListener("change", () => {
    actions.setDaily(box.checked);
  });
  label.append(box, " Check once a day");
  buttons.append(label);
  section.append(
    buttons,
    el(
      "p",
      "juvo-setup-note",
      "A check asks GitHub for Juvo's newest version and sends nothing about you. Juvo never installs anything by itself.",
    ),
  );
  root.replaceChildren(section);
}
