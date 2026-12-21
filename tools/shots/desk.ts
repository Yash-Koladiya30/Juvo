/**
 * Juvo at work over an app, for the README: the app's real bar, panel and
 * overlay pages, laid over Juvo's own test page and told what the app would
 * tell them. `?s=<scene>` picks the moment.
 */
import "@fontsource/jost/400.css";
import type { BarUpdate } from "../../src/bar";
import type { OverlayItem, OverlayScene } from "../../src/overlay";

const scene = new URLSearchParams(location.search).get("s") ?? "working";
const REQUEST = "Fill in my name and save";

function pause(ms: number): Promise<void> {
  return new Promise((done) => {
    window.setTimeout(done, ms);
  });
}

function frame(id: string): HTMLIFrameElement {
  const node = document.getElementById(id);
  // Not `instanceof`: WebKit answers no for a frame whose page set its style.
  if (node?.tagName !== "IFRAME") throw new Error(`no frame ${id}`);
  return node as HTMLIFrameElement;
}

/** Tells one of Juvo's pages something, as the app would. */
async function tell(id: string, event: string, payload: unknown): Promise<void> {
  await frame(id).contentWindow?.juvoEmit?.(event, payload);
}

/** Where something in the app window is on this page. */
function placeOf(selector: string): { x: number; y: number; width: number; height: number } {
  const app = frame("app");
  const node = app.contentDocument?.querySelector(selector);
  if (!node) throw new Error(`no ${selector}`);
  const inner = node.getBoundingClientRect();
  const outer = app.getBoundingClientRect();
  return {
    x: outer.x + inner.x,
    y: outer.y + inner.y,
    width: inner.width,
    height: inner.height,
  };
}

function marks(items: OverlayItem[]): OverlayScene {
  return { items, origin: { x: 0, y: 0 }, scale: 1 };
}

/** The user's own pointer, with the Spark keeping it company. */
async function pointAt(x: number, y: number): Promise<void> {
  const arrow = document.getElementById("pointer");
  if (arrow) {
    arrow.dataset.shown = "true";
    arrow.style.left = `${String(x)}px`;
    arrow.style.top = `${String(y)}px`;
  }
  await tell("overlay", "pointer", { at: { x, y } });
}

/** What the bar and the overlay both hear. */
async function both(event: "listening" | "task", updates: BarUpdate[]): Promise<void> {
  for (const update of updates) {
    await tell("bar", event, update);
    await tell("overlay", event, update);
    await tell("panel", event, update);
  }
}

function show(name: "bar" | "panel"): void {
  const glass = document.querySelector<HTMLElement>(`.${name}`);
  if (glass) glass.dataset.shown = "true";
}

const typed: BarUpdate[] = [
  { state: "thinking", request: REQUEST },
  { state: "step", why: "Type the name", target: "textfield “Name”" },
];

async function play(): Promise<void> {
  const app = frame("app").contentDocument;
  const name = app?.querySelector<HTMLInputElement>("#name");
  // The test page's own heading says what it is for; the window has a title.
  app?.querySelector("h1")?.remove();
  switch (scene) {
    case "rest":
      await pointAt(820, 330);
      break;
    case "listening":
      show("bar");
      await pointAt(820, 330);
      await both("listening", [
        { state: "listening" },
        { state: "level", level: 0.8 },
        { state: "partial", text: "Fill in my name and" },
      ]);
      break;
    case "working":
      show("bar");
      if (name) name.value = "Asha Rao";
      await both("task", [
        ...typed,
        { state: "step", why: "Save the profile", target: "button “Save”" },
      ]);
      await tell("overlay", "overlay", marks([{ kind: "halo", rect: placeOf("#save") }]));
      break;
    case "confirm":
      show("bar");
      await both("task", [
        { state: "thinking", request: "Delete my account" },
        { state: "step", why: "Delete the account", target: "button “Delete account”" },
        { state: "confirm", question: "Click “Delete account”? (deletes something)" },
      ]);
      await tell("overlay", "overlay", marks([{ kind: "halo", rect: placeOf("#delete") }]));
      break;
    case "done":
      show("bar");
      if (name) name.value = "Asha Rao";
      await both("task", [
        ...typed,
        { state: "step", why: "Save the profile", target: "button “Save”" },
      ]);
      await tell("overlay", "overlay", marks([{ kind: "halo", rect: placeOf("#save") }]));
      await both("task", [
        { state: "finished", summary: "Filled in your name and saved the profile." },
        { state: "skill_offer", steps: 2 },
      ]);
      await tell("overlay", "overlay", marks([]));
      break;
    case "teach": {
      show("bar");
      const field = placeOf("#name");
      await both("task", [
        { state: "mode", mode: "teach" },
        { state: "thinking", request: "Show me how to change my name" },
        { state: "step", why: "Type your name", target: "textfield “Name”" },
      ]);
      await tell(
        "overlay",
        "overlay",
        marks([
          { kind: "halo", rect: field },
          {
            kind: "badge",
            at: { x: field.x + field.width + 22, y: field.y + field.height / 2 },
            label: "1",
          },
          {
            kind: "caption",
            at: { x: field.x + field.width + 44, y: field.y - 8 },
            text: "Type into “Name”: “Asha Rao”",
          },
        ]),
      );
      break;
    }
    case "panel":
      show("panel");
      await tell("panel", "panel_opened", { welcome: false });
      break;
    default:
      break;
  }
  await pause(900);
  window.juvoShotReady = true;
}

window.addEventListener("load", () => {
  // The pages inside start by themselves; give them a moment to listen.
  void pause(900)
    .then(play)
    .catch((problem: unknown) => {
      document.title = `failed: ${String(problem)}`;
    });
});
