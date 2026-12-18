/**
 * What Juvo was asked to remember: every note, in the user's own words,
 * with a way to add one, delete one, or delete them all. Nothing is in
 * this list that the user did not put there.
 */

/** Mirrors `Note` in `juvo-core`. */
export interface Note {
  id: number;
  text: string;
  at_ms: number;
}

/** Mirrors `RecentStatus` in the app. */
export interface RecentStatus {
  /** Juvo keeps the last few requests. */
  on: boolean;
  /** Oldest first. */
  items: { text: string; done: boolean; at_ms: number }[];
}

export interface NotesActions {
  add: (text: string) => void;
  remove: (id: number) => void;
  clear: () => void;
  /** Keep the last few requests, or not (which also forgets them). */
  setRecent: (on: boolean) => void;
  clearRecent: () => void;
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

function recentSection(recent: RecentStatus, actions: NotesActions): HTMLElement {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Recent requests"));
  const label = el("label", "juvo-setup-check");
  const box = el("input", "");
  box.type = "checkbox";
  box.checked = recent.on;
  box.addEventListener("change", () => {
    actions.setRecent(box.checked);
  });
  label.append(box, " Remember my last few requests");
  section.append(label);
  if (recent.items.length > 0) {
    const list = el("ul", "juvo-setup-list");
    // Newest first for reading.
    for (const item of [...recent.items].reverse()) {
      const row = el("li", "juvo-setup-row");
      row.append(
        el("span", "juvo-notes-text", item.text),
        el("span", "juvo-setup-state", item.done ? "Done" : "Not finished"),
      );
      list.append(row);
    }
    const buttons = el("div", "juvo-setup-buttons");
    const clear = el("button", "juvo-button", "Forget these requests");
    clear.type = "button";
    clear.addEventListener("click", actions.clearRecent);
    buttons.append(clear);
    section.append(list, buttons);
  }
  section.append(
    el(
      "p",
      "juvo-setup-note",
      recent.on
        ? "Juvo keeps your last 15 requests on this computer, so you can say “do that again”. With an account chosen, they go along with your requests. Switching this off forgets them."
        : "Juvo forgets each request when it is done.",
    ),
  );
  return section;
}

export function renderNotes(
  root: HTMLElement,
  notes: Note[],
  actions: NotesActions,
  recent: RecentStatus = { on: false, items: [] },
): void {
  const section = el("section", "juvo-setup-section");
  section.append(
    el("h2", "juvo-setup-heading", "What Juvo remembers"),
    el(
      "p",
      "juvo-setup-note",
      "Say or type “remember that …” and Juvo keeps it for later requests. Notes stay on this computer; with an account chosen, they go along with your requests.",
    ),
  );
  const list = el("ul", "juvo-setup-list");
  for (const note of notes) {
    const item = el("li", "juvo-setup-row");
    item.append(el("span", "juvo-notes-text", note.text));
    const remove = el("button", "juvo-button", "Forget");
    remove.type = "button";
    remove.setAttribute("aria-label", `Forget: ${note.text}`);
    remove.addEventListener("click", () => {
      actions.remove(note.id);
    });
    item.append(remove);
    list.append(item);
  }
  if (notes.length === 0) {
    section.append(el("p", "juvo-notes-none", "Nothing yet."));
  } else {
    section.append(list);
  }

  const form = el("form", "juvo-setup-buttons");
  const input = el("input", "juvo-field");
  input.type = "text";
  input.autocomplete = "off";
  input.maxLength = 200;
  input.placeholder = "My manager is Priya";
  input.setAttribute("aria-label", "Something for Juvo to remember");
  const add = el("button", "juvo-button", "Remember this");
  add.type = "submit";
  form.append(input, add);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text) actions.add(text);
  });
  if (notes.length > 0) {
    const clear = el("button", "juvo-button juvo-button-danger", "Forget everything");
    clear.type = "button";
    clear.addEventListener("click", actions.clear);
    form.append(clear);
  }
  section.append(form);
  root.replaceChildren(section, recentSection(recent, actions));
}
