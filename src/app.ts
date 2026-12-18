import { renderSky } from "./sky";

export interface AppInfo {
  name: string;
  version: string;
}

/**
 * Renders the top of the window: the app's name and version over the sky
 * scene. Returns the scene, so the caller can keep it in step with the clock.
 */
export function renderShell(
  root: HTMLElement,
  info: AppInfo,
  hour: number = new Date().getHours(),
): HTMLElement {
  root.replaceChildren();
  const title = document.createElement("h1");
  title.className = "juvo-title";
  title.textContent = info.name;
  const sub = document.createElement("p");
  sub.className = "juvo-sub";
  sub.textContent = `v${info.version} · on this device`;
  const sky = renderSky(hour, title, sub);
  root.append(sky);
  return sky;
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
      button.setAttribute("role", "tab");
      button.setAttribute("aria-selected", String(tab === selected));
      button.addEventListener("click", () => {
        onSelect(tab);
      });
      return button;
    }),
  );
}
