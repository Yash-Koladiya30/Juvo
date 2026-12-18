export interface AppInfo {
  name: string;
  version: string;
}

/** Renders the placeholder shell. Real UI arrives in M4. */
export function renderShell(root: HTMLElement, info: AppInfo): void {
  root.replaceChildren();
  const title = document.createElement("h1");
  title.className = "juvo-title";
  title.textContent = info.name;
  const sub = document.createElement("p");
  sub.className = "juvo-sub";
  sub.textContent = `v${info.version} · on this device`;
  root.append(title, sub);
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
