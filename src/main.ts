import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderShell, type AppInfo } from "./app";
import { firstBar, nextBar, renderBar, type BarActions, type BarUpdate, type Mode } from "./bar";
import type { ListeningStatus } from "./listening";

/** Asks the app to do something; commands that are not there yet do nothing. */
function ask(command: string, args?: Record<string, unknown>): void {
  void invoke(command, args).catch(() => undefined);
}

async function startBar(root: HTMLElement): Promise<void> {
  let view = firstBar(await invoke<ListeningStatus>("listening_status"));
  let countdown: number | undefined;
  const actions: BarActions = {
    answer: (yes) => {
      ask("answer_confirm", { yes });
    },
    resume: () => {
      ask("resume_task");
    },
    stop: () => {
      ask("stop_task");
    },
    setMode: (mode: Mode) => {
      ask("set_mode", { mode });
    },
    ask: (text) => {
      ask("ask", { text });
    },
  };
  const apply = (update: BarUpdate): void => {
    view = nextBar(view, update);
    renderBar(root, view, actions);
    // One timer runs the countdown while the confirm card is open.
    if (view.confirm && countdown === undefined) {
      countdown = window.setInterval(() => {
        apply({ state: "tick" });
      }, 1000);
    } else if (!view.confirm && countdown !== undefined) {
      window.clearInterval(countdown);
      countdown = undefined;
    }
  };
  renderBar(root, view, actions);
  await listen<BarUpdate>("listening", (event) => {
    apply(event.payload);
  });
  await listen<BarUpdate>("task", (event) => {
    apply(event.payload);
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
  const bar = document.createElement("section");
  bar.setAttribute("aria-label", "Juvo Bar");
  root.append(bar);
  await startBar(bar);
}

void boot();
