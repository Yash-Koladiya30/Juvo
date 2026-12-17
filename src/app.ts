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
