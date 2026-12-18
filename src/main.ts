import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  emptyActivity,
  renderActivity,
  type ActivityActions,
  type ActivityEntry,
  type ActivityView,
} from "./activity";
import {
  firstAccounts,
  renderAccounts,
  type AccountsActions,
  type AccountsStatus,
  type AccountsUpdate,
  type AccountsView,
} from "./accounts";
import { renderShell, renderTabs, type AppInfo } from "./app";
import { firstBar, nextBar, renderBar, type BarActions, type BarUpdate, type Mode } from "./bar";
import type { ListeningStatus } from "./listening";
import { renderSettings, type Issue, type Settings, type SettingsView } from "./settings";
import {
  firstSetup,
  nextSetup,
  renderSetup,
  setupNeeded,
  type SetupActions,
  type SetupStatus,
  type SetupUpdate,
  type SetupView,
} from "./setup";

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

/** The activity log: loaded each time its tab is opened. */
function startActivity(root: HTMLElement): () => void {
  let view: ActivityView = emptyActivity;
  const show = (next: ActivityView): void => {
    view = next;
    renderActivity(root, view, actions);
  };
  const load = (): void => {
    invoke<ActivityEntry[]>("activity_list")
      .then((entries) => {
        show({ ...view, entries, confirmingDelete: false });
      })
      .catch((problem: unknown) => {
        show({ ...view, notice: String(problem) });
      });
  };
  const actions: ActivityActions = {
    setFilter: (filter) => {
      show({ ...view, filter });
    },
    exportAll: () => {
      invoke<string>("activity_export")
        .then((path) => {
          show({ ...view, notice: `Saved to ${path}` });
        })
        .catch((problem: unknown) => {
          show({ ...view, notice: String(problem) });
        });
    },
    askDelete: () => {
      show({ ...view, confirmingDelete: true });
    },
    answerDelete: (confirmed) => {
      if (!confirmed) {
        show({ ...view, confirmingDelete: false });
        return;
      }
      invoke("activity_delete_all")
        .then(() => {
          show({ ...emptyActivity, notice: "The activity log was deleted." });
        })
        .catch((problem: unknown) => {
          show({ ...view, confirmingDelete: false, notice: String(problem) });
        });
    },
  };
  show(view);
  return load;
}

/** The Settings screen: every change is checked and saved by the app. */
function startSettings(root: HTMLElement, about: AppInfo): () => void {
  const show = (next: SettingsView): void => {
    renderSettings(root, next, about, change);
  };
  const change = (next: Settings): void => {
    // Show the edit at once; the app answers with what was saved or what is wrong.
    show({ settings: next, issues: [], saved: false });
    invoke<Settings>("settings_set", { settings: next })
      .then((saved) => {
        show({ settings: saved, issues: [], saved: true });
      })
      .catch((problems: unknown) => {
        const issues = Array.isArray(problems)
          ? (problems as Issue[])
          : [{ field: "", problem: String(problems) }];
        show({ settings: next, issues, saved: false });
      });
  };
  return () => {
    // Read again each time: Setup changes parts this screen carries along.
    void invoke<Settings>("settings_get").then((settings) => {
      show({ settings, issues: [], saved: false });
    });
  };
}

/** Who does the thinking: this computer, or an account the user has. */
async function startAccounts(root: HTMLElement, changed: () => void): Promise<void> {
  let view: AccountsView = firstAccounts(await invoke<AccountsStatus>("accounts_status"));
  const show = (next: AccountsView): void => {
    view = next;
    renderAccounts(root, view, actions);
  };
  const fail = (problem: unknown): void => {
    show({ ...view, busy: null, problem: String(problem) });
  };
  const loadModels = (id: string): void => {
    invoke<string[]>("accounts_models", { id })
      .then((models) => {
        show({ ...view, models: { ...view.models, [id]: models } });
      })
      .catch(fail);
  };
  /** Shows the new state and asks connected accounts for their models. */
  const settle = (status: AccountsStatus): void => {
    show({ ...view, status, busy: null, problem: null });
    for (const account of status.accounts) {
      if (account.connected && !view.models[account.id]) loadModels(account.id);
    }
    changed();
  };
  const run = (busy: string | null, command: string, args?: Record<string, unknown>): void => {
    show({ ...view, busy, problem: null });
    invoke<AccountsStatus>(command, args).then(settle).catch(fail);
  };
  const actions: AccountsActions = {
    useLocal: () => {
      run(null, "accounts_use", { id: null, model: null });
    },
    signIn: () => {
      show({ ...view, busy: "chatgpt", problem: null });
      invoke("accounts_sign_in").catch(fail);
    },
    signOut: () => {
      run("chatgpt", "accounts_sign_out");
    },
    saveKey: (id, key) => {
      show({ ...view, busy: id, problem: null });
      invoke<string[]>("accounts_set_key", { id, key })
        .then((models) => {
          view = { ...view, models: { ...view.models, [id]: models } };
          return invoke<AccountsStatus>("accounts_status");
        })
        .then(settle)
        .catch(fail);
    },
    removeKey: (id) => {
      show({ ...view, busy: id, problem: null, models: { ...view.models, [id]: undefined } });
      invoke("accounts_set_key", { id, key: "" })
        .then(() => invoke<AccountsStatus>("accounts_status"))
        .then(settle)
        .catch(fail);
    },
    pick: (id, model) => {
      show({ ...view, picked: { ...view.picked, [id]: model } });
    },
    use: (id, model) => {
      run(id, "accounts_use", { id, model });
    },
    setScreenshots: (id, send) => {
      run(null, "accounts_set_screenshots", { id, send });
    },
    find: () => {
      run("find", "accounts_find");
    },
  };
  settle(view.status);
  await listen<AccountsUpdate>("accounts", (event) => {
    if (event.payload.state === "signed_in") {
      void invoke<AccountsStatus>("accounts_status").then(settle);
    } else {
      fail(event.payload.problem);
    }
  });
}

/** The Setup screen: what is missing, downloads and permission requests. */
async function startSetup(root: HTMLElement): Promise<{ needed: boolean; load: () => void }> {
  let view: SetupView = firstSetup(await invoke<SetupStatus>("setup_status"));
  const show = (next: SetupView): void => {
    view = next;
    renderSetup(root, view, actions);
  };
  const load = (): void => {
    void invoke<SetupStatus>("setup_status").then((status) => {
      show({ ...view, status });
    });
  };
  const fail = (problem: unknown): void => {
    show({ ...view, problem: String(problem) });
  };
  const actions: SetupActions = {
    download: () => {
      show({ ...view, problem: null, status: { ...view.status, downloading: true } });
      invoke("setup_download").catch((problem: unknown) => {
        show({ ...view, problem: String(problem), status: { ...view.status, downloading: false } });
      });
    },
    cancel: () => {
      ask("setup_cancel");
    },
    allow: (permission) => {
      invoke("setup_request_permission", { permission }).then(load).catch(fail);
    },
    openSettings: (permission) => {
      invoke("setup_open_settings", { permission }).catch(fail);
    },
    refresh: load,
    restart: () => {
      ask("setup_restart");
    },
  };
  show(view);
  await listen<SetupUpdate>("setup", (event) => {
    show(nextSetup(view, event.payload));
  });
  // Permissions are changed in the system's settings: look again on return.
  window.addEventListener("focus", () => {
    if (!root.parentElement?.hidden) load();
  });
  return { needed: setupNeeded(view.status), load };
}

const TABS = ["Juvo", "Activity", "Settings", "Setup"] as const;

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
  const tabs = document.createElement("nav");
  const bar = document.createElement("section");
  bar.setAttribute("aria-label", "Juvo Bar");
  const activity = document.createElement("section");
  activity.setAttribute("aria-label", "Activity");
  activity.hidden = true;
  const settings = document.createElement("section");
  settings.setAttribute("aria-label", "Settings");
  settings.hidden = true;
  const setup = document.createElement("section");
  setup.setAttribute("aria-label", "Setup");
  setup.hidden = true;
  root.append(tabs, bar, activity, settings, setup);
  const accounts = document.createElement("div");
  const needs = document.createElement("div");
  setup.append(accounts, needs);
  const firstRun = await startSetup(needs).catch(() => ({ needed: false, load: () => undefined }));
  // Choosing an account changes which models are still to download.
  await startAccounts(accounts, firstRun.load).catch(() => undefined);
  const loadActivity = startActivity(activity);
  const loadSettings = startSettings(settings, info);
  const select = (tab: string): void => {
    renderTabs(tabs, TABS, tab, select);
    bar.hidden = tab !== "Juvo";
    activity.hidden = tab !== "Activity";
    settings.hidden = tab !== "Settings";
    if (tab === "Activity") loadActivity();
    setup.hidden = tab !== "Setup";
    if (tab === "Settings") loadSettings();
    if (tab === "Setup") firstRun.load();
  };
  // A new install starts on Setup; after that, on the bar.
  select(firstRun.needed ? "Setup" : "Juvo");
  await startBar(bar);
}

void boot();
