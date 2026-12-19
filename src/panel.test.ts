import { describe, expect, it, vi } from "vitest";
import type { AccountRow, AccountsStatus } from "./accounts";
import { firstBar, nextBar, type BarUpdate } from "./bar";
import {
  LIVE_OFF,
  LIVE_ON,
  PANEL_TABS,
  WELCOME,
  createPanel,
  panelDetail,
  panelStatus,
  plannerDestination,
  type PanelActions,
} from "./panel";

const start = firstBar({ hotkey: "Ctrl+Space", problem: null });

function after(...updates: BarUpdate[]) {
  return updates.reduce(nextBar, start);
}

function actions(): PanelActions {
  return {
    ask: vi.fn(),
    setMode: vi.fn(),
    stop: vi.fn(),
    resume: vi.fn(),
    answer: vi.fn(),
    open: vi.fn(),
    quit: vi.fn(),
    setLive: vi.fn(),
  };
}

function made(view = start, welcome = false) {
  const root = document.createElement("main");
  document.body.replaceChildren(root);
  const did = actions();
  const panel = createPanel(root, did);
  panel.update(view, { welcome });
  return { root, did, panel };
}

function named(root: HTMLElement, label: string): HTMLButtonElement {
  const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
  if (!found) throw new Error(`no button ${label}`);
  return found;
}

function row(over: Partial<AccountRow>): AccountRow {
  return {
    id: "chat_gpt",
    kind: "chat_gpt",
    name: null,
    connected: true,
    email: null,
    model: null,
    send_screenshots: true,
    cloud: true,
    sign_in: true,
    speech: false,
    ...over,
  };
}

function accounts(using: string | null, rows: AccountRow[]): AccountsStatus {
  return { using, voice: null, system_speech: [], speaks: false, accounts: rows };
}

describe("what the panel says", () => {
  it("is ready and says how to talk while nothing happens", () => {
    expect(panelStatus(start)).toBe("Ready");
    expect(panelDetail(start)).toBe("");
    const { root } = made();
    expect(root.querySelector(".panel-hint")?.textContent).toBe(
      "Hold Ctrl+Space to talk, or tap it to type.",
    );
    expect(root.querySelector<HTMLElement>(".panel-now")?.hidden).toBe(true);
  });

  it("follows a request from thinking to the result", () => {
    const thinking = after({ state: "thinking", request: "Open Notes." });
    expect([panelStatus(thinking), panelDetail(thinking)]).toEqual(["Thinking…", "Open Notes."]);
    const working = nextBar(thinking, { state: "step", why: "open the app", target: null });
    expect([panelStatus(working), panelDetail(working)]).toEqual(["Working", "open the app"]);
    const done = nextBar(working, { state: "finished", summary: "Opened Notes." });
    expect([panelStatus(done), panelDetail(done)]).toEqual(["Done", "Opened Notes."]);
    const stopped = nextBar(working, { state: "stopped" });
    expect(panelStatus(stopped)).toBe("Not finished");
  });

  it("shows what Juvo hears while the user talks", () => {
    const hearing = after({ state: "listening" }, { state: "partial", text: "open the" });
    expect([panelStatus(hearing), panelDetail(hearing)]).toEqual(["Listening…", "open the…"]);
  });

  it("says Setup is over only when it has just been finished", () => {
    expect(made(start, true).root.querySelector<HTMLElement>(".panel-welcome")?.hidden).toBe(false);
    expect(made(start, true).root.textContent).toContain(WELCOME);
    expect(made(start, false).root.querySelector<HTMLElement>(".panel-welcome")?.hidden).toBe(true);
  });
});

describe("where requests go", () => {
  it("is this device without an account", () => {
    expect(plannerDestination(accounts(null, [row({})]))).toBeNull();
    // An account that is no longer listed is not guessed at.
    expect(plannerDestination(accounts("gone", [row({})]))).toBeNull();
  });

  it("names the service, or the program on this computer", () => {
    expect(plannerDestination(accounts("chat_gpt", [row({})]))).toBe("ChatGPT plan");
    const ollama = row({ id: "ollama", kind: "ollama", cloud: false, sign_in: false });
    expect(plannerDestination(accounts("ollama", [row({}), ollama]))).toBe("Ollama on this device");
  });

  it("stands out when it leaves the computer", () => {
    const { root, panel } = made();
    const where = root.querySelector(".panel-where");
    expect(where?.textContent).toBe("On this device");
    expect(where?.classList.contains("is-cloud")).toBe(false);
    panel.update(nextBar(start, { state: "destination", cloud: "ChatGPT plan" }), {
      welcome: false,
    });
    expect(where?.textContent).toBe("→ ChatGPT plan");
    expect(where?.classList.contains("is-cloud")).toBe(true);
  });
});

describe("what the user can do in it", () => {
  it("asks with what was typed, and nothing when the field is empty", () => {
    const { root, did } = made();
    const input = root.querySelector<HTMLInputElement>(".panel-field");
    const form = root.querySelector("form");
    if (!input || !form) throw new Error("no field");
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(did.ask).not.toHaveBeenCalled();
    input.value = "  open the calculator ";
    form.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(did.ask).toHaveBeenCalledWith("open the calculator");
    expect(input.value).toBe("");
  });

  it("keeps what is being typed while Juvo's state changes", () => {
    const { root, panel } = made();
    const input = root.querySelector<HTMLInputElement>(".panel-field");
    if (!input) throw new Error("no field");
    input.value = "half a request";
    panel.update(after({ state: "thinking", request: "x" }), { welcome: false });
    expect(root.querySelector<HTMLInputElement>(".panel-field")).toBe(input);
    expect(input.value).toBe("half a request");
  });

  it("puts the cursor in the field when it opens", () => {
    const { root, panel } = made();
    panel.focus();
    expect(document.activeElement).toBe(root.querySelector(".panel-field"));
  });

  it("shows the mode in use and switches modes", () => {
    const { root, did, panel } = made();
    const pressed = () =>
      [...root.querySelectorAll(".panel-mode")]
        .filter((b) => b.getAttribute("aria-pressed") === "true")
        .map((b) => b.textContent);
    expect(pressed()).toEqual(["Assist"]);
    expect(root.querySelector(".panel-mode-hint")?.textContent).toBe(
      "Acts without taking your mouse",
    );
    named(root, "Teach").click();
    expect(did.setMode).toHaveBeenCalledWith("teach");
    panel.update(nextBar(start, { state: "mode", mode: "teach" }), { welcome: false });
    expect(pressed()).toEqual(["Teach"]);
  });

  it("offers Stop only while Juvo works", () => {
    expect(made().root.textContent).not.toContain("Stop");
    const { root, did } = made(after({ state: "thinking", request: "x" }));
    named(root, "Stop").click();
    expect(did.stop).toHaveBeenCalledOnce();
  });

  it("answers a question, and resumes after the user took over", () => {
    const asking = after(
      { state: "thinking", request: "x" },
      { state: "confirm", question: "Close the tab?" },
    );
    const { root, did } = made(asking);
    expect(panelStatus(asking)).toBe("Asking you first");
    expect(root.querySelector(".panel-detail")?.textContent).toBe("Close the tab?");
    named(root, "Cancel").click();
    named(root, "Do it").click();
    expect(did.answer).toHaveBeenNthCalledWith(1, false);
    expect(did.answer).toHaveBeenNthCalledWith(2, true);

    const paused = after({ state: "thinking", request: "x" }, { state: "paused" });
    const second = made(paused);
    named(second.root, "Resume").click();
    named(second.root, "Stop").click();
    expect(second.did.resume).toHaveBeenCalledOnce();
    expect(second.did.stop).toHaveBeenCalledOnce();
  });

  it("opens the main window on each tab, and quits", () => {
    const { root, did } = made();
    for (const tab of PANEL_TABS) named(root, tab).click();
    expect(vi.mocked(did.open).mock.calls.map((c) => c[0])).toEqual([...PANEL_TABS]);
    named(root, "Quit Juvo").click();
    expect(did.quit).toHaveBeenCalledOnce();
  });

  it("switches Live with one press and says what it does", () => {
    const { root, did, panel } = made();
    const live = root.querySelector<HTMLButtonElement>('[role="switch"]');
    if (!live) throw new Error("no Live switch");
    expect(live.getAttribute("aria-checked")).toBe("false");
    expect(root.textContent).toContain(LIVE_OFF);
    live.click();
    expect(did.setLive).toHaveBeenCalledWith(true);

    panel.update(after({ state: "live_ready" }), { welcome: false });
    expect(live.getAttribute("aria-checked")).toBe("true");
    expect(root.textContent).toContain(LIVE_ON);
    live.click();
    expect(did.setLive).toHaveBeenLastCalledWith(false);

    panel.update(start, { welcome: false, liveProblem: "Juvo cannot hear yet." });
    expect(root.querySelector('[role="alert"]')?.textContent).toBe("Juvo cannot hear yet.");
  });
});
