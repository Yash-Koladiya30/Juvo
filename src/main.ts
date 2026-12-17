import { invoke } from "@tauri-apps/api/core";
import { renderShell, type AppInfo } from "./app";

async function boot(): Promise<void> {
  const root = document.getElementById("app");
  if (!root) return;
  let info: AppInfo = { name: "Juvo", version: "dev" };
  try {
    info = await invoke<AppInfo>("app_info");
  } catch {
    // Running outside Tauri (plain browser dev server): keep defaults.
  }
  renderShell(root, info);
}

void boot();
