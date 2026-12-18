/**
 * The last part of Setup: a first request, tried safely. In Preview mode
 * Juvo shows what it would do and changes nothing, so this doubles as the
 * microphone test and the introduction to the modes.
 */

import { MODES, phaseOf, type BarView, type Mode } from "./bar";

/** Harmless, needs no model, and has a result the user can see. */
export const FIRST_REQUEST = "Open the calculator";

export interface TryoutActions {
  setMode: (mode: Mode) => void;
  ask: (text: string) => void;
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

/** What Juvo is doing with the practice request, in one line. */
export function tryoutLine(view: BarView): string {
  switch (phaseOf(view)) {
    case "summary":
      return view.summary?.text ?? "";
    case "thinking":
    case "working":
      return view.steps.at(-1)?.text ?? "Thinking…";
    default:
      return view.hearing.message;
  }
}

export function renderTryout(root: HTMLElement, view: BarView, actions: TryoutActions): void {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Try it"));
  const practising = view.mode === "preview";

  const steps = el("ol", "juvo-tryout-steps");
  const first = el("li", "");
  first.append(
    el(
      "p",
      "juvo-tryout-text",
      practising
        ? "Preview mode is on: Juvo shows what it would do and changes nothing."
        : "Start in Preview mode: Juvo shows what it would do and changes nothing.",
    ),
  );
  if (!practising) {
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(
      button(
        "Switch to Preview",
        () => {
          actions.setMode("preview");
        },
        true,
      ),
    );
    first.append(buttons);
  }

  const second = el("li", "");
  second.append(
    el(
      "p",
      "juvo-tryout-text",
      `Hold ${view.hearing.hotkey} and say “${FIRST_REQUEST}”. Let go when you are done.`,
    ),
  );
  const meter = el("div", "juvo-bar-meter");
  meter.setAttribute("aria-hidden", "true");
  meter.style.setProperty("--level", view.hearing.level.toFixed(2));
  const line = el("p", "juvo-tryout-line", tryoutLine(view));
  line.setAttribute("role", "status");
  const buttons = el("div", "juvo-setup-buttons");
  buttons.append(
    button("Or try it without speaking", () => {
      actions.ask(FIRST_REQUEST);
    }),
  );
  second.append(meter, line, buttons);

  const third = el("li", "");
  third.append(
    el(
      "p",
      "juvo-tryout-text",
      "Pick how much Juvo may do. You can change it any time in the bar.",
    ),
  );
  const modes = el("ul", "juvo-setup-list");
  for (const m of MODES) {
    const item = el("li", "juvo-setup-row");
    const current = m.mode === view.mode;
    item.dataset.done = String(current);
    const text = el("div", "juvo-setup-text");
    text.append(el("strong", "juvo-setup-name", m.label), el("span", "juvo-setup-why", m.hint));
    item.append(text);
    if (current) {
      item.append(el("span", "juvo-setup-state", "In use"));
    } else {
      item.append(
        button(`Use ${m.label}`, () => {
          actions.setMode(m.mode);
        }),
      );
    }
    modes.append(item);
  }
  third.append(modes);

  steps.append(first, second, third);
  section.append(
    steps,
    el(
      "p",
      "juvo-setup-note",
      "To stop Juvo at any time, press Esc twice or say “Juvo, stop”. Touching the mouse or keyboard pauses it.",
    ),
  );
  root.replaceChildren(section);
}
