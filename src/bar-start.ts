import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  firstBar,
  nextBar,
  renderBar,
  type BarActions,
  type BarUpdate,
  type BarView,
  type Mode,
} from "./bar";
import type { ListeningStatus } from "./listening";

/** Asks the app to do something; commands that are not there yet do nothing. */
function ask(command: string, args?: Record<string, unknown>): void {
  void invoke(command, args).catch(() => undefined);
}

/**
 * Runs a Juvo Bar in `root`: fed by what the app hears and does, and
 * sending the user's answers back. `onView` is told after every change.
 */
export async function startBar(
  root: HTMLElement,
  onView: (view: BarView) => void = () => undefined,
  ownWindow = false,
): Promise<void> {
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
    saveSkill: (name) => {
      invoke("skill_save", { name })
        .then(() => {
          apply({ state: "skill_saved", ok: true });
        })
        .catch(() => {
          apply({ state: "skill_saved", ok: false });
        });
    },
    ...(ownWindow
      ? {
          openMain: () => {
            ask("bar_open_main");
          },
        }
      : {}),
  };
  const apply = (update: BarUpdate): void => {
    view = nextBar(view, update);
    renderBar(root, view, actions);
    onView(view);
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
  onView(view);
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
