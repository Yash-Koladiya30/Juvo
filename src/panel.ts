/**
 * Juvo's panel under its icon in the menu bar: what Juvo is doing, a field
 * to ask, the four modes, Stop, and the way into the main window. Juvo
 * draws it itself, in its own light glass, instead of the system's menu.
 *
 * It follows the same updates as the bar (`nextBar`). `createPanel` builds
 * it once and `update` changes only what changed, so typing is never lost.
 */
import { accountTitle, type AccountsStatus } from "./accounts";
import { MODES, destinationLabel, phaseOf, type BarView, type Mode } from "./bar";

export type PanelTab = "Skills" | "Activity" | "Settings" | "Setup";
export const PANEL_TABS: readonly PanelTab[] = ["Skills", "Activity", "Settings", "Setup"];

export interface PanelActions {
  ask: (text: string) => void;
  setMode: (mode: Mode) => void;
  stop: () => void;
  resume: () => void;
  /** The answer to a question Juvo asks before a risky step. */
  answer: (yes: boolean) => void;
  open: (tab: PanelTab) => void;
  quit: () => void;
  /** Live on or off: keep listening, no key and no "Hey Juvo". */
  setLive: (on: boolean) => void;
}

export interface PanelState {
  /** Setup has just been finished: say that Juvo lives here now. */
  welcome: boolean;
  /** Why Live could not be switched on, if it could not. */
  liveProblem?: string | null;
}

export const LIVE_ON = "On: just speak. Juvo takes everything it hears as a request.";
export const LIVE_OFF = "Keep listening, with no key and no “Hey Juvo”.";

export const WELCOME =
  "Juvo lives here now. Click this icon whenever you need it, or just hold the talk key.";

/** A word or two for what Juvo is doing. */
export function panelStatus(view: BarView): string {
  switch (phaseOf(view)) {
    case "idle":
      return "Ready";
    case "listening":
      return "Listening…";
    case "thinking":
      return "Thinking…";
    case "working":
      return "Working";
    case "paused":
      return "Paused";
    case "confirm":
      return "Asking you first";
    case "summary":
      return view.summary?.ok ? "Done" : "Not finished";
  }
}

/** The line under the status: the step, the question or the result. */
export function panelDetail(view: BarView): string {
  switch (phaseOf(view)) {
    case "idle":
      return "";
    case "listening":
      return view.hearing.message;
    case "thinking":
      return view.request ?? "";
    case "working":
      return view.steps.at(-1)?.text ?? "";
    case "paused":
      return "You took over. Juvo waits until you say to go on.";
    case "confirm":
      return view.confirm?.question ?? "";
    case "summary":
      return view.summary?.text ?? "";
  }
}

/**
 * Where requests go, from the chosen account: `null` while Juvo thinks on
 * this computer. A program on this computer says so.
 */
export function plannerDestination(status: AccountsStatus): string | null {
  const row = status.accounts.find((a) => a.id === status.using);
  if (!row) return null;
  const title = accountTitle(row);
  return row.cloud ? title : `${title} on this device`;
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

export interface Panel {
  update: (view: BarView, state: PanelState) => void;
  /** Puts the cursor in the request field. */
  focus: () => void;
}

/** Builds the panel in `root`. */
export function createPanel(root: HTMLElement, actions: PanelActions): Panel {
  root.replaceChildren();
  root.classList.add("juvo-panel");

  const head = el("header", "panel-head");
  const mascot = el("img", "panel-mascot");
  mascot.src = "/juvo.png";
  mascot.alt = "";
  mascot.width = 40;
  mascot.height = 40;
  const who = el("div", "panel-who");
  const status = el("span", "panel-status", "Ready");
  status.setAttribute("role", "status");
  who.append(el("span", "panel-name", "Juvo"), status);
  const where = el("span", "panel-where");
  where.title = "Where your requests go";
  head.append(mascot, who, where);

  const welcome = el("p", "panel-welcome", WELCOME);

  const now = el("section", "panel-now");
  now.setAttribute("aria-label", "What Juvo is doing");
  const detail = el("p", "panel-detail");
  const buttons = el("div", "panel-buttons");
  now.append(detail, buttons);

  const form = el("form", "panel-ask");
  const input = el("input", "panel-field");
  input.type = "text";
  input.placeholder = "Ask Juvo…";
  input.setAttribute("aria-label", "Ask Juvo");
  input.autocomplete = "off";
  const go = el("button", "panel-go", "Ask");
  go.type = "submit";
  form.append(input, go);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text === "") return;
    input.value = "";
    actions.ask(text);
  });
  const hint = el("p", "panel-hint");

  // Live: one switch, and Juvo keeps listening until it is switched off.
  const live = el("div", "panel-live");
  const liveSwitch = el("button", "panel-live-switch");
  liveSwitch.type = "button";
  liveSwitch.setAttribute("role", "switch");
  liveSwitch.setAttribute("aria-checked", "false");
  liveSwitch.append(el("span", "panel-live-knob"), el("span", "panel-live-name", "Live"));
  const liveText = el("span", "panel-live-text", LIVE_OFF);
  live.append(liveSwitch, liveText);
  liveSwitch.addEventListener("click", () => {
    actions.setLive(liveSwitch.getAttribute("aria-checked") !== "true");
  });
  const liveProblem = el("p", "panel-live-problem");
  liveProblem.setAttribute("role", "alert");
  liveProblem.hidden = true;

  const modes = el("div", "panel-modes");
  modes.setAttribute("role", "group");
  modes.setAttribute("aria-label", "Mode");
  const modeButtons = MODES.map(({ mode, label, hint: why }) => {
    const b = button(label, "panel-mode", () => {
      actions.setMode(mode);
    });
    b.dataset.mode = mode;
    b.title = why;
    return b;
  });
  modes.append(...modeButtons);
  const modeHint = el("p", "panel-mode-hint");

  const links = el("nav", "panel-links");
  links.setAttribute("aria-label", "Open Juvo");
  links.append(
    ...PANEL_TABS.map((tab) =>
      button(tab, "panel-link", () => {
        actions.open(tab);
      }),
    ),
  );

  const foot = el("footer", "panel-foot");
  foot.append(
    el("span", "panel-keys", "Press Esc twice to stop Juvo."),
    button("Quit Juvo", "panel-quit", actions.quit),
  );

  root.append(head, welcome, now, form, hint, live, liveProblem, modes, modeHint, links, foot);

  // The buttons under the detail change with the phase; they are only
  // rebuilt when that changes, so a focused button stays focused.
  let shownPhase = "";
  const setButtons = (phase: string): void => {
    if (phase === shownPhase) return;
    shownPhase = phase;
    const stop = (): HTMLButtonElement => button("Stop", "panel-stop", actions.stop);
    switch (phase) {
      case "confirm":
        buttons.replaceChildren(
          button("Do it", "panel-yes", () => {
            actions.answer(true);
          }),
          button("Cancel", "panel-no", () => {
            actions.answer(false);
          }),
        );
        break;
      case "paused":
        buttons.replaceChildren(button("Resume", "panel-yes", actions.resume), stop());
        break;
      case "thinking":
      case "working":
        buttons.replaceChildren(stop());
        break;
      default:
        buttons.replaceChildren();
    }
  };

  return {
    update: (view, state) => {
      const phase = phaseOf(view);
      status.textContent = panelStatus(view);
      root.dataset.phase = phase;
      where.textContent = destinationLabel(view.cloud);
      where.classList.toggle("is-cloud", view.cloud !== null);
      welcome.hidden = !state.welcome;
      const text = panelDetail(view);
      detail.textContent = text;
      now.hidden = phase === "idle";
      setButtons(phase);
      hint.textContent = view.hearing.message;
      hint.hidden = phase !== "idle";
      const on = view.hearing.live;
      liveSwitch.setAttribute("aria-checked", String(on));
      liveText.textContent = on ? LIVE_ON : LIVE_OFF;
      liveProblem.textContent = state.liveProblem ?? "";
      liveProblem.hidden = !state.liveProblem;
      for (const b of modeButtons) {
        b.setAttribute("aria-pressed", String(b.dataset.mode === view.mode));
      }
      modeHint.textContent = MODES.find((m) => m.mode === view.mode)?.hint ?? "";
    },
    focus: () => {
      input.focus();
    },
  };
}
