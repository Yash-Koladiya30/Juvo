// Juvo's panel under its menu-bar icon, in its own window.

import "@fontsource/great-vibes/400.css";
import "@fontsource/josefin-sans/600.css";
import "@fontsource/jost/400.css";
import "@fontsource/jost/500.css";
import "@fontsource/jost/600.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AccountsStatus } from "./accounts";
import { firstBar, nextBar, type BarUpdate, type Mode } from "./bar";
import type { ListeningStatus } from "./listening";
import { createPanel, plannerDestination } from "./panel";

function tell(command: string, args?: Record<string, unknown>): void {
  void invoke(command, args).catch(() => undefined);
}

async function boot(): Promise<void> {
  const root = document.getElementById("panel");
  if (!root) return;
  let view = firstBar(await invoke<ListeningStatus>("listening_status"));
  let welcome = false;
  let liveProblem: string | null = null;
  const panel = createPanel(root, {
    ask: (text) => {
      tell("ask", { text });
      // The bar shows how it goes; the panel is out of the way.
      tell("panel_hide");
    },
    setMode: (mode) => {
      tell("set_mode", { mode });
    },
    stop: () => {
      tell("stop_task");
    },
    resume: () => {
      tell("resume_task");
    },
    answer: (yes) => {
      tell("answer_confirm", { yes });
    },
    open: (tab) => {
      tell("panel_open_main", { tab });
    },
    quit: () => {
      tell("panel_quit");
    },
    setLive: (on) => {
      invoke<boolean>("live_set", { on })
        .then((live) => {
          liveProblem = null;
          apply({ state: live ? "live_ready" : "live_off" });
        })
        .catch((problem: unknown) => {
          liveProblem = typeof problem === "string" ? problem : "Live could not be switched on.";
          show();
        });
    },
  });
  const show = (): void => {
    panel.update(view, { welcome, liveProblem });
  };
  const apply = (update: BarUpdate): void => {
    view = nextBar(view, update);
    show();
  };
  // The mode and the chosen account can change elsewhere: look again.
  const refresh = async (): Promise<void> => {
    const mode = await invoke<Mode | null>("current_mode").catch(() => null);
    if (mode) apply({ state: "mode", mode });
    const accounts = await invoke<AccountsStatus>("accounts_status").catch(() => null);
    if (accounts) apply({ state: "destination", cloud: plannerDestination(accounts) });
  };
  show();
  await listen<BarUpdate>("listening", (event) => {
    apply(event.payload);
  });
  await listen<BarUpdate>("task", (event) => {
    apply(event.payload);
  });
  await listen<{ welcome: boolean }>("panel_opened", (event) => {
    welcome = event.payload.welcome;
    show();
    panel.focus();
    void refresh();
  });
  // The window is as tall as the panel.
  new ResizeObserver(() => {
    tell("panel_resize", { height: Math.ceil(root.getBoundingClientRect().height) });
  }).observe(root);
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") tell("panel_hide");
  });
  void refresh();
}

void boot();
