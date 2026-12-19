/**
 * Setup one step at a time: a row of numbered steps at the top, one step's
 * content below it, and Back / Next at the bottom. Every step can also be
 * reached by its number, so nothing is locked behind another.
 */

export interface Step {
  id: string;
  title: string;
  body: HTMLElement;
}

export interface StepperActions {
  go: (index: number) => void;
  /** Back from the first step. Without it, the first step has no Back. */
  back?: () => void;
  /** Next on the last step. */
  finish: () => void;
}

/** The step to show: `wanted`, kept inside the steps there are. */
export function clampStep(wanted: number, count: number): number {
  if (count <= 0) return 0;
  return Math.min(Math.max(0, Math.trunc(wanted)), count - 1);
}

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = className;
  b.textContent = label;
  b.addEventListener("click", onClick);
  return b;
}

/**
 * Shows step `current` of `steps` in `root`. The steps' bodies are moved
 * into `root` once and only hidden or shown after that, so what they hold
 * (a half-typed key, a running download) is never lost.
 */
export function renderStepper(
  root: HTMLElement,
  steps: readonly Step[],
  current: number,
  actions: StepperActions,
): void {
  const at = clampStep(current, steps.length);
  root.classList.add("juvo-stepper");

  let list = root.querySelector<HTMLOListElement>(":scope > .juvo-steps");
  if (!list) {
    list = document.createElement("ol");
    list.className = "juvo-steps";
    list.setAttribute("aria-label", "Setup steps");
    root.prepend(list);
  }
  list.replaceChildren(
    ...steps.map((step, i) => {
      const item = document.createElement("li");
      item.dataset.state = i < at ? "done" : i === at ? "current" : "next";
      const go = button(`${String(i + 1)}. ${step.title}`, "juvo-step", () => {
        actions.go(i);
      });
      if (i === at) go.setAttribute("aria-current", "step");
      item.append(go);
      return item;
    }),
  );

  let place = root.querySelector<HTMLElement>(":scope > .juvo-step-body");
  if (!place) {
    place = document.createElement("div");
    place.className = "juvo-step-body";
    list.after(place);
  }
  for (const [i, step] of steps.entries()) {
    if (step.body.parentElement !== place) place.append(step.body);
    step.body.hidden = i !== at;
  }

  let nav = root.querySelector<HTMLElement>(":scope > .juvo-step-nav");
  if (!nav) {
    nav = document.createElement("div");
    nav.className = "juvo-step-nav";
    place.after(nav);
  }
  const count = document.createElement("span");
  count.className = "juvo-step-count";
  count.textContent = steps.length > 0 ? `Step ${String(at + 1)} of ${String(steps.length)}` : "";
  const back =
    at > 0
      ? button("Back", "juvo-button", () => {
          actions.go(at - 1);
        })
      : actions.back
        ? button("Back", "juvo-button", actions.back)
        : null;
  const last = at >= steps.length - 1;
  const next = button(
    last ? "Done" : "Next",
    "juvo-button juvo-button-primary",
    last
      ? actions.finish
      : () => {
          actions.go(at + 1);
        },
  );
  nav.replaceChildren(...(back ? [back] : []), count, next);
}
