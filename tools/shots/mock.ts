/**
 * A stand-in for Juvo's Rust side, for taking the README's screenshots.
 * The pages are the app's real ones; only the answers to their questions
 * come from here. The data is made up and names no real person.
 *
 * `?s=<scene>` on a page picks what it shows.
 */
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { AccountRow, AccountsStatus } from "../../src/accounts";
import type { ActivityEntry } from "../../src/activity";
import type { AppInfo } from "../../src/app";
import type { BarUpdate } from "../../src/bar";
import type { ListeningStatus } from "../../src/listening";
import type { Note, RecentStatus } from "../../src/notes";
import type { Settings } from "../../src/settings";
import type { SetupStatus } from "../../src/setup";
import type { Sharing } from "../../src/sharing";
import type { SkillRow } from "../../src/skills";
import type { UpdateStatus } from "../../src/updates";

declare global {
  interface Window {
    /** Set when the scene is drawn and the picture can be taken. */
    juvoShotReady?: boolean;
    /** Sends an update to this page, as the app would. */
    juvoEmit?: (event: string, payload: unknown) => Promise<void>;
  }
}

const scene = new URLSearchParams(location.search).get("s") ?? "home";
/** A new install: nothing chosen, nothing downloaded. */
const fresh = scene === "choice";
const NOW = Date.UTC(2026, 11, 21, 10, 30);
const MINUTE = 60_000;

function service(id: string, kind: AccountRow["kind"], name: string | null): AccountRow {
  return {
    id,
    kind,
    name,
    connected: false,
    email: null,
    model: null,
    send_screenshots: true,
    cloud: true,
    missing: false,
    sign_in: kind === "chat_gpt" || kind === "codex" || name === "OpenRouter",
    speech: false,
  };
}

const accounts: AccountsStatus = {
  using: null,
  voice: fresh ? null : "system",
  system_speech: ["english"],
  speaks: false,
  accounts: [
    service("chatgpt", "chat_gpt", null),
    { ...service("codex", "codex", null), missing: true },
    service("anthropic", "anthropic", null),
    service("openai", "open_ai", null),
    service("gemini", "gemini", null),
    service("openai_compatible.openrouter", "open_ai_compatible", "OpenRouter"),
    service("openai_compatible.deepseek", "open_ai_compatible", "DeepSeek"),
    ...(fresh
      ? []
      : [
          {
            ...service("ollama", "ollama", "Ollama"),
            connected: true,
            cloud: false,
            sign_in: false,
          },
        ]),
  ],
};

const setup: SetupStatus = {
  models: [
    {
      id: "whisper-small-int8",
      name: "Whisper small",
      role: "speech_to_text",
      bytes: 360_000_000,
      installed: !fresh,
    },
    {
      id: "kws-zipformer-gigaspeech-3.3m",
      name: "Wake word (zipformer 3.3M)",
      role: "wake_word",
      bytes: 5_000_000,
      installed: !fresh,
    },
    {
      id: "qwen3.5-4b-q4",
      name: "Qwen3.5 4B",
      role: "planner",
      bytes: 2_700_000_000,
      installed: !fresh,
    },
  ],
  permissions: [
    { permission: "Microphone", status: "Granted", can_ask: false },
    { permission: "Accessibility", status: "Granted", can_ask: false },
    { permission: "InputMonitoring", status: "Granted", can_ask: false },
    { permission: "ScreenRecording", status: "Denied", can_ask: true },
    { permission: "SpeechRecognition", status: "Granted", can_ask: false },
  ],
  downloading: false,
};

const listening: ListeningStatus = {
  hotkey: "Ctrl+Space",
  problem: null,
  talk_keys: { hold: "Fn", twice: "Right Option" },
  live: false,
};

const sharing: Sharing = {
  only: null,
  apps: [
    { id: "com.apple.Notes", name: "Notes" },
    { id: "com.apple.Safari", name: "Safari" },
    { id: "com.apple.mail", name: "Mail" },
  ],
};

const settings: Settings = {
  general: {
    hotkey: "Ctrl+Space",
    wake_word_enabled: true,
    wake_sensitivity: 0.5,
    speech_languages: ["english", "hindi"],
    ui_locale: "en-US",
  },
  modes: { default_mode: "assist", autopilot_allowed: false },
  safety: {
    confirm_countdown_secs: 10,
    max_steps: 40,
    max_replans: 5,
    task_timeout_secs: 300,
    stop_double_esc_ms: 600,
  },
  privacy: {
    private_window_app: null,
    audit_retention_days: 30,
    telemetry: false,
    crash_reports: false,
  },
  ui: { motion: "system", bar_position: null, spark_follows_pointer: true },
};

const skills: SkillRow[] = [
  {
    id: "weekly-report",
    name: "Weekly report",
    phrases: ["do my weekly report", "weekly report"],
    steps: [
      "Open Numbers",
      "Click button “Export”",
      "Type “Weekly report” into textfield “Name”",
      "Click button “Save”",
    ],
  },
  {
    id: "new-note",
    name: "New shopping note",
    phrases: ["start a shopping list"],
    steps: ["Open Notes", "Click button “New Note”", "Type “Shopping” into textfield “Title”"],
  },
];

function entry(
  minutesAgo: number,
  app: string | null,
  action: string,
  more: Partial<ActivityEntry> = {},
): ActivityEntry {
  return {
    at_ms: NOW - minutesAgo * MINUTE,
    app,
    mode: "assist",
    action,
    shortcut: null,
    opened: null,
    target_role: null,
    target_label: null,
    via: "accessibility",
    result: "done",
    ...more,
  };
}

const activity: ActivityEntry[] = [
  entry(2, "Notes", "done"),
  entry(2, "Notes", "click", { target_role: "button", target_label: "Save" }),
  entry(3, "Notes", "type", { target_role: "textfield", target_label: "Title" }),
  entry(3, null, "open", { opened: "Notes", via: null }),
  entry(41, "Mail", "click", {
    target_role: "button",
    target_label: "Send",
    result: "cancelled",
  }),
  entry(42, "Mail", "type", { target_role: "textfield", target_label: "Subject" }),
  entry(95, "Safari", "key", { shortcut: "cmd+t", via: "targeted_input" }),
  entry(96, "Safari", "scroll", { target_role: "list", target_label: "Results" }),
  entry(180, "Calculator", "quit", { opened: "Calculator", via: null }),
  entry(181, null, "open", { opened: "Calculator", via: null }),
];

const notes: Note[] = [
  { id: 1, text: "My manager is Sam", at_ms: NOW - 3 * 24 * 60 * MINUTE },
  { id: 2, text: "Invoices live in the Finance folder", at_ms: NOW - 26 * 60 * MINUTE },
];

const recent: RecentStatus = {
  on: true,
  items: [
    { text: "open the calculator", done: true, at_ms: NOW - 181 * MINUTE },
    { text: "start a shopping list", done: true, at_ms: NOW - 3 * MINUTE },
  ],
};

const info: AppInfo = { name: "Juvo", version: "0.1.0" };
const updates: UpdateStatus = { current: "0.1.0", daily: false, newer: null };

/** A window that is only as tall as what it shows. */
function fitFrame(height: unknown): null {
  const frame = window.frameElement;
  if (frame instanceof HTMLElement && typeof height === "number") {
    frame.style.height = `${String(height)}px`;
  }
  return null;
}

mockIPC(
  (command, args): unknown => {
    const given = (args ?? {}) as Record<string, unknown>;
    switch (command) {
      case "app_info":
        return info;
      case "current_mode":
        return "assist";
      case "listening_status":
        return listening;
      case "live_status":
        return false;
      case "setup_status":
        return setup;
      case "sharing_status":
      case "sharing_set":
        return sharing;
      case "settings_get":
        return settings;
      case "settings_set":
        return given.settings;
      case "skills_list":
        return skills;
      case "activity_list":
        return activity;
      case "notes_list":
        return notes;
      case "recent_list":
        return recent;
      case "update_status":
        return updates;
      case "accounts_models":
        return ["llama3.2", "qwen3:8b"];
      case "bar_resize":
      case "panel_resize":
        return fitFrame(given.height);
      default:
        return command.startsWith("accounts_") ? accounts : null;
    }
  },
  { shouldMockEvents: true },
);

window.juvoEmit = (event, payload) => emit(event, payload);

function pause(ms: number): Promise<void> {
  return new Promise((done) => {
    window.setTimeout(done, ms);
  });
}

function press(selector: string, text: string): void {
  for (const node of document.querySelectorAll<HTMLElement>(selector)) {
    if (node.textContent.includes(text)) {
      node.click();
      return;
    }
  }
}

/** The main window's scenes: a tab, and for Setup one of its steps. */
const MAIN: Record<string, { tab: string; step?: string }> = {
  home: { tab: "Juvo" },
  skills: { tab: "Skills" },
  activity: { tab: "Activity" },
  settings: { tab: "Settings" },
  choice: { tab: "Setup" },
  thinking: { tab: "Setup", step: "Thinking" },
  voice: { tab: "Setup", step: "Voice" },
  permissions: { tab: "Setup", step: "Downloads" },
  privacy: { tab: "Setup", step: "Privacy" },
  try: { tab: "Setup", step: "Try it" },
};

/** What the menu-bar panel is told, scene by scene. */
const PANEL: Record<string, BarUpdate[]> = {
  home: [],
  working: [
    { state: "thinking", request: "Fill in my name and save" },
    { state: "step", why: "Type the name", target: "textfield “Name”" },
  ],
};

async function play(): Promise<void> {
  const page = location.pathname;
  if (page.endsWith("/panel.html")) {
    await pause(400);
    await emit("panel_opened", { welcome: false });
    for (const update of PANEL[scene] ?? []) await emit("task", update);
  } else if (page === "/" || page.endsWith("/index.html")) {
    const want = MAIN[scene] ?? { tab: "Juvo" };
    for (let i = 0; i < 40 && !document.querySelector(".juvo-tab"); i += 1) await pause(100);
    await pause(300);
    press(".juvo-tab", want.tab);
    await pause(200);
    if (want.step) press(".juvo-step", want.step);
    // Choosing a step scrolls to it; the picture starts at the top.
    await pause(300);
    window.scrollTo(0, 0);
  } else {
    // Pages inside the desktop picture are driven by it.
    return;
  }
  await pause(500);
  window.juvoShotReady = true;
}

window.addEventListener("load", () => {
  void play();
});
