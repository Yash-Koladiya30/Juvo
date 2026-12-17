import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderShell, type AppInfo } from "./app";
import {
  firstView,
  nextView,
  renderListening,
  type ListeningStatus,
  type ListeningUpdate,
} from "./listening";

async function startListening(root: HTMLElement): Promise<void> {
  let view = firstView(await invoke<ListeningStatus>("listening_status"));
  renderListening(root, view);
  await listen<ListeningUpdate>("listening", (event) => {
    view = nextView(view, event.payload);
    renderListening(root, view);
  });
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") void invoke("cancel_listening");
  });
}

async function boot(): Promise<void> {
  const root = document.getElementById("app");
  if (!root) return;
  let info: AppInfo = { name: "Juvo", version: "dev" };
  try {
    info = await invoke<AppInfo>("app_info");
  } catch {
    // Running outside Tauri (plain browser dev server): keep defaults.
    renderShell(root, info);
    return;
  }
  renderShell(root, info);
  const panel = document.createElement("section");
  root.append(panel);
  await startListening(panel);
}

void boot();
