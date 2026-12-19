import { renderSky } from "./sky";

export interface AppInfo {
  name: string;
  version: string;
}

/**
 * Renders the window's frame: the living scene behind everything, and the
 * app's name and version on top of it.
 */
export function renderShell(root: HTMLElement, info: AppInfo): void {
  root.replaceChildren();
  // One scene per page, behind the app and not inside it.
  root.parentElement?.querySelector(":scope > .juvo-sky")?.remove();
  root.before(renderSky());
  const head = document.createElement("header");
  head.className = "juvo-head";
  const title = document.createElement("h1");
  title.className = "juvo-title";
  title.textContent = info.name;
  const sub = document.createElement("p");
  sub.className = "juvo-sub";
  sub.textContent = `v${info.version} · on this device`;
  head.append(title, sub);
  root.append(head);
}

/** Draws a row of tabs. `onSelect` is told which one was chosen. */
export function renderTabs(
  root: HTMLElement,
  tabs: readonly string[],
  selected: string,
  onSelect: (tab: string) => void,
): void {
  root.className = "juvo-tabs";
  root.setAttribute("role", "tablist");
  root.replaceChildren(
    ...tabs.map((tab) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "juvo-tab";
      button.textContent = tab;
      // For the CSS that keeps the width the same when the tab is chosen.
      button.dataset.label = tab;
      button.setAttribute("role", "tab");
      button.setAttribute("aria-selected", String(tab === selected));
      button.addEventListener("click", () => {
        onSelect(tab);
      });
      return button;
    }),
  );
}
