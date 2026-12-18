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

export interface NotesActions {
  add: (text: string) => void;
  remove: (id: number) => void;
  clear: () => void;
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

export function renderNotes(root: HTMLElement, notes: Note[], actions: NotesActions): void {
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
  root.replaceChildren(section);
}
