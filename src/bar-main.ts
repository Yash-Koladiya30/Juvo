// The Juvo Bar's own window: a frosted strip at the top of the screen.

import "@fontsource/josefin-sans/600.css";
import "@fontsource/jost/400.css";
import "@fontsource/jost/500.css";
import "@fontsource/jost/600.css";
import "@fontsource/ibm-plex-mono/400.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { phaseOf, type Phase } from "./bar";
import { startBar } from "./bar-start";
import { showing, windowHeight } from "./bar-window";

function tell(command: string, args?: Record<string, unknown>): void {
  void invoke(command, args).catch(() => undefined);
}

async function boot(): Promise<void> {
  const root = document.getElementById("bar");
  if (!root) return;
  let typing = false;
  let last: Phase = "idle";
  let timer: number | undefined;
  const input = (): HTMLInputElement | null => root.querySelector<HTMLInputElement>("#juvo-ask");

  const arrange = (): void => {
    const want = showing(last, typing);
    window.clearTimeout(timer);
    timer = undefined;
    if (want.visible) tell("bar_show", { focus: false });
    if (want.hideAfter !== null) {
      timer = window.setTimeout(() => {
        tell("bar_hide");
      }, want.hideAfter);
    }
  };
  const leaveTyping = (): void => {
    if (!typing) return;
    typing = false;
    arrange();
  };

  await startBar(
    root,
    (view) => {
      last = phaseOf(view);
      arrange();
    },
    true,
  );

  // The window is as tall as the bar, so nothing invisible blocks clicks.
  new ResizeObserver(() => {
    tell("bar_resize", { height: windowHeight(root.getBoundingClientRect().height) });
  }).observe(root);

  // A tap on the talk key opens the bar for typing.
  await listen("bar_type", () => {
    typing = true;
    arrange();
    tell("bar_show", { focus: true });
    input()?.focus();
  });
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") leaveTyping();
  });
  window.addEventListener("blur", () => {
    // Left with nothing typed: the bar goes. Text in the field keeps it.
    if (!input()?.value.trim()) leaveTyping();
  });
  root.addEventListener("submit", () => {
    typing = false;
  });

  // Dragged somewhere else: remember the place.
  root.addEventListener("pointerup", () => {
    tell("bar_remember");
  });
}

void boot();
