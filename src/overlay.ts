/**
 * What Juvo draws over other apps: the Focus Halo before a step, Teach
 * mode's arrows, badges and captions, and the Progress Ribbon along the
 * top edge. The overlay window lets every click through, so nothing here
 * is interactive.
 */
import type { TaskUpdate } from "./bar";

interface Point {
  x: number;
  y: number;
}

interface Rect extends Point {
  width: number;
  height: number;
}

/** Mirrors `OverlayItem` in `juvo-core`. */
export type OverlayItem =
  | { kind: "halo"; rect: Rect }
  | { kind: "arrow"; from: Point; to: Point }
  | { kind: "badge"; at: Point; label: string }
  | { kind: "caption"; at: Point; text: string };

/** A scene from the app, with how to turn its positions into this window's. */
export interface OverlayScene {
  items: OverlayItem[];
  /** The overlay window's top-left corner, in the scene's units. */
  origin: Point;
  /** Scene units per CSS pixel (Windows reports physical pixels). */
  scale: number;
}

function local(p: Point, scene: OverlayScene): Point {
  const scale = scene.scale > 0 ? scene.scale : 1;
  return { x: (p.x - scene.origin.x) / scale, y: (p.y - scene.origin.y) / scale };
}

function place(node: HTMLElement, at: Point): void {
  node.style.left = `${at.x.toFixed(1)}px`;
  node.style.top = `${at.y.toFixed(1)}px`;
}

function mark(className: string, text?: string): HTMLElement {
  const node = document.createElement("div");
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Draws a scene, replacing the one before. An empty scene clears everything. */
export function renderScene(root: HTMLElement, scene: OverlayScene): void {
  const scale = scene.scale > 0 ? scene.scale : 1;
  const nodes = scene.items.map((item) => {
    switch (item.kind) {
      case "halo": {
        const node = mark("juvo-halo");
        place(node, local(item.rect, scene));
        node.style.width = `${(item.rect.width / scale).toFixed(1)}px`;
        node.style.height = `${(item.rect.height / scale).toFixed(1)}px`;
        return node;
      }
      case "arrow": {
        const [from, to] = [local(item.from, scene), local(item.to, scene)];
        const node = mark("juvo-arrow");
        place(node, from);
        node.style.width = `${Math.hypot(to.x - from.x, to.y - from.y).toFixed(1)}px`;
        const angle = Math.atan2(to.y - from.y, to.x - from.x);
        node.style.transform = `rotate(${angle.toFixed(4)}rad)`;
        return node;
      }
      case "badge": {
        const node = mark("juvo-badge", item.label);
        place(node, local(item.at, scene));
        return node;
      }
      case "caption": {
        const node = mark("juvo-caption", item.text);
        place(node, local(item.at, scene));
        return node;
      }
    }
  });
  root.replaceChildren(...nodes);
}

/** How far the Progress Ribbon has filled, 0 to 1, and whether it shows. */
export interface Ribbon {
  shown: boolean;
  steps: number;
  done: boolean;
}

export const idleRibbon: Ribbon = { shown: false, steps: 0, done: false };

export function nextRibbon(ribbon: Ribbon, update: TaskUpdate): Ribbon {
  switch (update.state) {
    case "thinking":
      return { shown: true, steps: 0, done: false };
    case "step":
      return ribbon.shown ? { ...ribbon, steps: ribbon.steps + 1 } : ribbon;
    case "finished":
      return ribbon.shown ? { ...ribbon, done: true } : ribbon;
    case "gave_up":
    case "stopped":
      return idleRibbon;
    default:
      return ribbon;
  }
}

/**
 * The number of steps is not known ahead, so each step covers a share of
 * what is left: the ribbon always moves and only a finished task fills it.
 */
export function ribbonShare(ribbon: Ribbon): number {
  if (!ribbon.shown) return 0;
  if (ribbon.done) return 1;
  return 0.06 + 0.84 * (1 - 0.72 ** ribbon.steps);
}

export function renderRibbon(node: HTMLElement, ribbon: Ribbon): void {
  node.dataset.shown = String(ribbon.shown);
  node.dataset.done = String(ribbon.done);
  node.style.setProperty("--share", ribbonShare(ribbon).toFixed(3));
}
