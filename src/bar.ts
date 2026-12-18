/**
 * The Juvo Bar: one place that shows what Juvo hears, plans, does and asks.
 *
 * `nextBar` turns updates from the app into a view; `renderBar` draws it.
 * Nothing here talks to the app directly, so every state is tested.
 */
import { firstView, nextView, type ListeningStatus, type ListeningUpdate } from "./listening";
import type { ListeningView } from "./listening";

export type Mode = "preview" | "assist" | "autopilot" | "teach";

export const MODES: readonly { mode: Mode; label: string; hint: string }[] = [
  { mode: "preview", label: "Preview", hint: "Shows each step, does nothing" },
  { mode: "assist", label: "Assist", hint: "Acts without taking your mouse" },
  { mode: "autopilot", label: "Autopilot", hint: "May use the mouse and keyboard" },
  { mode: "teach", label: "Teach", hint: "Shows you how, never clicks" },
];

/** What the app reports while it works on a request. */
export type TaskUpdate =
  | { state: "thinking"; request: string }
  | { state: "step"; why: string | null; target: string | null }
  | { state: "confirm"; question: string; seconds: number }
  | { state: "confirm_closed" }
  | { state: "paused" }
  | { state: "resumed" }
  | { state: "note"; text: string }
  | { state: "finished"; summary: string }
  | { state: "gave_up"; reason: string }
  | { state: "stopped" }
  | { state: "mode"; mode: Mode }
  /** `null` means everything stays on this device. */
  | { state: "destination"; cloud: string | null }
  /** The task just finished can be saved as a skill of this many steps. */
  | { state: "skill_offer"; steps: number };

/** A second passed while the confirm card is open. */
export interface Tick {
  state: "tick";
}

/** The offered task was saved as a skill (or could not be). */
export interface SkillSaved {
  state: "skill_saved";
  ok: boolean;
}

export type BarUpdate = ListeningUpdate | TaskUpdate | Tick | SkillSaved;

export type Phase =
  "idle" | "listening" | "thinking" | "working" | "paused" | "confirm" | "summary";

export interface Step {
  text: string;
  done: boolean;
}

export interface BarView {
  hearing: ListeningView;
  mode: Mode;
  /** Where requests are sent, or `null` for "on this device". */
  cloud: string | null;
  /** The request being worked on. */
  request: string | null;
  steps: Step[];
  working: boolean;
  paused: boolean;
  confirm: { question: string; seconds: number; left: number } | null;
  summary: { text: string; ok: boolean } | null;
  /** Something Juvo said along the way. */
  note: string | null;
  /** Steps of the finished task that can be saved as a skill, if it can. */
  offer: number | null;
}

/** Older steps are dropped from view; the count stays right. */
const SHOWN_STEPS = 4;

export function firstBar(status: ListeningStatus, mode: Mode = "assist"): BarView {
  return {
    hearing: firstView(status),
    mode,
    cloud: null,
    request: null,
    steps: [],
    working: false,
    paused: false,
    confirm: null,
    summary: null,
    note: null,
    offer: null,
  };
}

function isListeningUpdate(update: BarUpdate): update is ListeningUpdate {
  return [
    "wake_ready",
    "listening",
    "level",
    "partial",
    "heard",
    "said",
    "no_speech",
    "cancelled",
    "failed",
  ].includes(update.state);
}

function stepText(why: string | null, target: string | null): string {
  if (why && why.trim() !== "") return why.trim();
  return target && target.trim() !== "" ? `Use “${target.trim()}”` : "Working…";
}

function finish(view: BarView, text: string, ok: boolean): BarView {
  return {
    ...view,
    steps: view.steps.map((s) => ({ ...s, done: ok || s.done })),
    working: false,
    paused: false,
    confirm: null,
    summary: { text, ok },
  };
}

export function nextBar(view: BarView, update: BarUpdate): BarView {
  if (isListeningUpdate(update)) {
    const hearing = nextView(view.hearing, update);
    // Starting to talk clears the last result out of the way.
    return update.state === "listening"
      ? { ...view, hearing, summary: null, note: null }
      : { ...view, hearing };
  }
  switch (update.state) {
    case "thinking":
      return {
        ...view,
        request: update.request,
        steps: [],
        working: true,
        paused: false,
        confirm: null,
        summary: null,
        note: null,
        offer: null,
      };
    case "step":
      return {
        ...view,
        working: true,
        steps: [
          ...view.steps.map((s) => ({ ...s, done: true })),
          { text: stepText(update.why, update.target), done: false },
        ],
      };
    case "confirm":
      return {
        ...view,
        confirm: { question: update.question, seconds: update.seconds, left: update.seconds },
      };
    case "tick":
      return view.confirm
        ? { ...view, confirm: { ...view.confirm, left: Math.max(0, view.confirm.left - 1) } }
        : view;
    case "confirm_closed":
      return { ...view, confirm: null };
    case "paused":
      return view.working ? { ...view, paused: true, confirm: null } : view;
    case "resumed":
      return { ...view, paused: false };
    case "note":
      return { ...view, note: update.text };
    case "finished":
      return finish(view, update.summary, true);
    case "gave_up":
      return finish(view, update.reason, false);
    case "stopped":
      return finish(view, "Stopped.", false);
    case "mode":
      return { ...view, mode: update.mode };
    case "destination":
      return { ...view, cloud: update.cloud };
    case "skill_offer":
      return { ...view, offer: update.steps };
    case "skill_saved":
      return {
        ...view,
        offer: null,
        note: update.ok
          ? "Saved as a skill. Ask for it the same way and Juvo will do it again."
          : "That could not be saved as a skill.",
      };
  }
}

export function phaseOf(view: BarView): Phase {
  if (view.confirm) return "confirm";
  if (view.paused) return "paused";
  if (view.hearing.listening) return "listening";
  if (view.working) return view.steps.length > 0 ? "working" : "thinking";
  if (view.summary) return "summary";
  return "idle";
}

/** The one line that says what is going on now. */
export function headline(view: BarView): string {
  switch (phaseOf(view)) {
    case "confirm":
      // The question itself is on the card just below.
      return "Juvo asks first:";
    case "paused":
      return "Paused. You took over.";
    case "listening":
      return view.hearing.message;
    case "thinking":
      return "Thinking…";
    case "working":
      return view.steps.at(-1)?.text ?? "Working…";
    case "summary":
      return view.summary?.text ?? "";
    case "idle":
      return view.hearing.message;
  }
}

export function destinationLabel(cloud: string | null): string {
  return cloud ? `→ ${cloud}` : "On this device";
}

/** What the person does with the bar. */
export interface BarActions {
  /** The answer to the confirm card. */
  answer: (yes: boolean) => void;
  resume: () => void;
  /** Stops the task (also the paused card's Cancel). */
  stop: () => void;
  setMode: (mode: Mode) => void;
  /** A request typed into the bar. */
  ask: (text: string) => void;
  /** Saves the task just finished as a skill with this name. */
  saveSkill?: (name: string) => void;
  /** Only in the bar's own window: opens Juvo's main window. */
  openMain?: () => void;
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

function button(label: string, className: string, onClick: () => void): HTMLButtonElement {
  const b = el("button", className, label);
  b.type = "button";
  b.addEventListener("click", onClick);
  return b;
}

interface Parts {
  line: HTMLElement;
  meter: HTMLElement;
  plan: HTMLOListElement;
  note: HTMLElement;
  mode: HTMLSelectElement;
  where: HTMLElement;
  card: HTMLElement;
  save: HTMLButtonElement;
}

const built = new WeakMap<HTMLElement, Parts>();

function build(root: HTMLElement, actions: BarActions): Parts {
  root.classList.add("juvo-bar");
  root.replaceChildren();

  // The mascot; purely decorative here, the status line says what is going on.
  const mark = el("img", "juvo-bar-mark");
  mark.src = "/juvo.png";
  mark.alt = "";
  mark.width = 32;
  mark.height = 32;

  const middle = el("div", "juvo-bar-middle");
  const line = el("p", "juvo-bar-line");
  line.setAttribute("role", "status");
  const meter = el("div", "juvo-bar-meter");
  meter.setAttribute("aria-hidden", "true");
  const plan = el("ol", "juvo-bar-plan");
  plan.setAttribute("aria-label", "Steps");
  const note = el("p", "juvo-bar-note");
  const save = el("button", "juvo-button juvo-bar-save", "Save as Skill");
  save.type = "button";
  save.title = "Do this again later just by asking";
  save.hidden = true;
  middle.append(line, meter, plan, note, save);

  const side = el("div", "juvo-bar-side");
  const mode = el("select", "juvo-bar-mode");
  mode.id = "juvo-mode";
  mode.setAttribute("aria-label", "Mode");
  for (const m of MODES) {
    const option = el("option", "", m.label);
    option.value = m.mode;
    option.title = m.hint;
    mode.append(option);
  }
  mode.addEventListener("change", () => {
    const picked = MODES.find((m) => m.mode === mode.value);
    if (picked) actions.setMode(picked.mode);
  });
  const where = el("span", "juvo-bar-where");
  side.append(mode, where);
  const openMain = actions.openMain;
  if (openMain) {
    const more = button("Open Juvo", "juvo-button juvo-bar-more", openMain);
    more.title = "Activity, settings and setup";
    side.append(more);
  }

  const top = el("div", "juvo-bar-top");
  top.append(mark, middle, side);
  // In its own window the bar is moved by dragging these parts; controls
  // are left out so they still take clicks.
  for (const part of [root, top, mark, middle, line]) {
    part.setAttribute("data-tauri-drag-region", "");
  }
  const card = el("div", "juvo-bar-card");
  card.addEventListener("keydown", (event) => {
    if (card.dataset.kind !== "confirm" || event.target !== card) return;
    if (event.key === "Enter") actions.answer(true);
    else if (event.key === "Escape") actions.answer(false);
    else return;
    event.preventDefault();
    event.stopPropagation();
  });

  const form = el("form", "juvo-bar-ask");
  const input = el("input", "juvo-bar-input");
  input.id = "juvo-ask";
  input.type = "text";
  input.autocomplete = "off";
  input.placeholder = "Type a request";
  input.setAttribute("aria-label", "Type a request for Juvo");
  form.append(
    input,
    button("Ask", "juvo-button", () => undefined),
  );
  form.lastElementChild?.setAttribute("type", "submit");
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text === "") return;
    input.value = "";
    actions.ask(text);
  });
  root.append(top, card, form);

  const parts = { line, meter, plan, note, mode, where, card, save };
  built.set(root, parts);
  return parts;
}

function setText(node: HTMLElement, text: string): void {
  // Only touch the text when it changes, or screen readers repeat it.
  if (node.textContent !== text) node.textContent = text;
}

function renderCard(card: HTMLElement, view: BarView, actions: BarActions): void {
  const phase = phaseOf(view);
  const kind = phase === "confirm" || phase === "paused" ? phase : "";
  if (card.dataset.kind !== kind) {
    card.dataset.kind = kind;
    card.replaceChildren();
    card.hidden = kind === "";
    if (kind === "confirm") {
      card.setAttribute("role", "alertdialog");
      card.setAttribute("aria-label", "Juvo asks before it continues");
      const ring = el("span", "juvo-ring");
      const buttons = el("div", "juvo-bar-buttons");
      const cancel = button("Cancel", "juvo-button", () => {
        actions.answer(false);
      });
      buttons.append(
        button("Do it", "juvo-button juvo-button-primary", () => {
          actions.answer(true);
        }),
        cancel,
      );
      card.append(ring, el("p", "juvo-bar-question"), buttons);
      // The card itself takes the keys: Enter says yes, Escape says no.
      // Doing nothing cancels when the countdown ends.
      card.tabIndex = -1;
      card.focus();
    } else if (kind === "paused") {
      card.setAttribute("role", "group");
      card.setAttribute("aria-label", "Juvo is paused");
      const buttons = el("div", "juvo-bar-buttons");
      buttons.append(
        button("Resume", "juvo-button juvo-button-primary", actions.resume),
        button("Cancel", "juvo-button", actions.stop),
      );
      card.append(el("p", "juvo-bar-question", "Carry on where Juvo left off?"), buttons);
    }
  }
  if (view.confirm && kind === "confirm") {
    const question = card.querySelector<HTMLElement>(".juvo-bar-question");
    if (question) setText(question, view.confirm.question);
    const ring = card.querySelector<HTMLElement>(".juvo-ring");
    if (ring) {
      const share = view.confirm.seconds > 0 ? view.confirm.left / view.confirm.seconds : 0;
      ring.style.setProperty("--left", share.toFixed(3));
      setText(ring, String(view.confirm.left));
      ring.setAttribute("aria-label", `${String(view.confirm.left)} seconds left, then cancelled`);
    }
  }
}

/** Draws the view into `root`, updating in place. */
export function renderBar(root: HTMLElement, view: BarView, actions: BarActions): void {
  const parts = built.get(root) ?? build(root, actions);
  const phase = phaseOf(view);
  root.dataset.phase = phase;
  setText(parts.line, headline(view));
  parts.meter.style.setProperty("--level", view.hearing.level.toFixed(2));

  const shown = view.steps.slice(-SHOWN_STEPS);
  const first = view.steps.length - shown.length;
  parts.plan.hidden = shown.length === 0 || phase === "idle";
  parts.plan.start = first + 1;
  while (parts.plan.children.length > shown.length) parts.plan.lastElementChild?.remove();
  shown.forEach((step, i) => {
    const item = parts.plan.children.item(i) ?? parts.plan.appendChild(el("li", ""));
    if (!(item instanceof HTMLElement)) return;
    setText(item, step.text);
    item.dataset.done = String(step.done);
    const current = !step.done && view.working;
    if (current) item.setAttribute("aria-current", "step");
    else item.removeAttribute("aria-current");
  });

  // "Save as Skill" shows with the result of a task that can be saved.
  const saveSkill = actions.saveSkill;
  parts.save.hidden = view.offer === null || !saveSkill || phase !== "summary";
  parts.save.onclick = saveSkill
    ? () => {
        saveSkill(view.request ?? "My skill");
      }
    : null;
  parts.note.hidden = view.note === null;
  setText(parts.note, view.note ?? "");
  if (parts.mode.value !== view.mode) parts.mode.value = view.mode;
  setText(parts.where, destinationLabel(view.cloud));
  parts.where.dataset.cloud = String(view.cloud !== null);
  renderCard(parts.card, view, actions);
}
