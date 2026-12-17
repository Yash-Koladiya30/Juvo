// Test fixture for Juvo's end-to-end checks. The password field holds a
// known secret so tests can prove it never appears in any tree or log.
export const FIXTURE_SECRET = "fixture-secret-7Q9";

export function setupFixture(doc: Document): void {
  const byId = (id: string): HTMLElement => {
    const el = doc.getElementById(id);
    if (!el) throw new Error(`fixture element #${id} missing`);
    return el;
  };
  const input = (id: string): HTMLInputElement => {
    const el = byId(id);
    if (!(el instanceof HTMLInputElement)) throw new Error(`#${id} is not an input`);
    return el;
  };
  input("password").value = FIXTURE_SECRET;
  const status = byId("status");
  const dialog = byId("dialog");
  byId("save").addEventListener("click", () => {
    status.textContent = `Saved ${input("name").value}`.trim();
  });
  byId("delete").addEventListener("click", () => {
    dialog.hidden = false;
  });
  byId("cancel").addEventListener("click", () => {
    dialog.hidden = true;
  });
  byId("confirm-delete").addEventListener("click", () => {
    dialog.hidden = true;
    status.textContent = "Account deleted";
  });
}

if (typeof document !== "undefined" && document.getElementById("form")) {
  setupFixture(document);
}
