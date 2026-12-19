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
import { choiceNeeded, renderChoice } from "./choice";
import "@fontsource/great-vibes/400.css";
import "@fontsource/josefin-sans/600.css";
import "@fontsource/josefin-sans/700.css";
import "@fontsource/jost/400.css";
import "@fontsource/jost/500.css";
import "@fontsource/jost/600.css";
import "@fontsource/ibm-plex-mono/400.css";
import "@fontsource/ibm-plex-mono/500.css";
import { renderShell, renderTabs, type AppInfo } from "./app";
import { startBar } from "./bar-start";
import { renderNotes, type Note, type RecentStatus } from "./notes";
import { renderSharing, type Sharing } from "./sharing";
import { emptySkills, renderSkills, type SkillRow, type SkillsView } from "./skills";
import { clampStep, renderStepper, type Step } from "./stepper";
import { renderTryout } from "./tryout";
import { renderUpdates, type UpdateFound, type UpdateStatus, type UpdateView } from "./updates";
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
async function startAccounts(
  root: HTMLElement,
  voiceRoot: HTMLElement,
  changed: (status: AccountsStatus) => void,
): Promise<AccountsStatus> {
  let view: AccountsView = firstAccounts(await invoke<AccountsStatus>("accounts_status"));
  const show = (next: AccountsView): void => {
    view = next;
    renderAccounts(root, view, actions, voiceRoot);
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
    show({ ...view, status, busy: null, problem: null, keyOpen: null });
    for (const account of status.accounts) {
      if (account.connected && !view.models[account.id]) loadModels(account.id);
    }
    changed(status);
  };
  const run = (busy: string | null, command: string, args?: Record<string, unknown>): void => {
    show({ ...view, busy, problem: null });
    invoke<AccountsStatus>(command, args).then(settle).catch(fail);
  };
  const actions: AccountsActions = {
    useLocal: () => {
      run(null, "accounts_use", { id: null, model: null });
    },
    signIn: (id) => {
      show({ ...view, busy: id, problem: null });
      invoke("accounts_sign_in", { id }).catch(fail);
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
    setVoice: (id) => {
      const before = view.status.voice;
      show({ ...view, problem: null });
      invoke<AccountsStatus>("accounts_voice", { id })
        .then((status) => {
          view = { ...view, voiceChanged: view.voiceChanged || status.voice !== before };
          settle(status);
        })
        .catch(fail);
    },
    restart: () => {
      ask("setup_restart");
    },
    setSpeaks: (on) => {
      invoke<boolean>("spoken_set", { on })
        .then((speaks) => {
          show({ ...view, status: { ...view.status, speaks } });
        })
        .catch(fail);
    },
    sample: () => {
      ask("spoken_sample");
    },
    setLive: (on) => {
      invoke<boolean>("live_set", { on })
        .then((live) => {
          show({ ...view, live, problem: null });
        })
        .catch(fail);
    },
    openKey: (id) => {
      show({ ...view, keyOpen: id, problem: null });
    },
    getCodex: () => {
      void invoke("accounts_get_codex").catch(() => undefined);
    },
  };
  settle(view.status);
  void invoke<boolean>("live_status").then((live) => {
    show({ ...view, live });
  });
  // AI programs already running on this computer are found without asking.
  run("find", "accounts_find");
  await listen<AccountsUpdate>("accounts", (event) => {
    if (event.payload.state === "signed_in") {
      void invoke<AccountsStatus>("accounts_status").then(settle);
    } else {
      fail(event.payload.problem);
    }
  });
  return view.status;
}

/** The Skills tab: read again each time it opens. */
function startSkills(root: HTMLElement): () => void {
  let view: SkillsView = emptySkills;
  const show = (next: SkillsView): void => {
    view = next;
    renderSkills(root, view, actions);
  };
  const listed = (skills: SkillRow[]): void => {
    show({ ...view, skills, notice: null });
  };
  const fail = (problem: unknown): void => {
    show({ ...view, notice: String(problem) });
  };
  const actions = {
    run: (id: string): void => {
      invoke("skill_run", { id }).catch(fail);
    },
    rename: (id: string, name: string): void => {
      invoke<SkillRow[]>("skill_rename", { id, name }).then(listed).catch(fail);
    },
    setPhrases: (id: string, phrases: string[]): void => {
      invoke<SkillRow[]>("skill_set_phrases", { id, phrases }).then(listed).catch(fail);
    },
    remove: (id: string): void => {
      invoke<SkillRow[]>("skill_delete", { id }).then(listed).catch(fail);
    },
    exportSkill: (id: string): void => {
      invoke<string>("skill_export", { id })
        .then((path) => {
          show({ ...view, notice: `Saved to ${path}` });
        })
        .catch(fail);
    },
    review: (text: string): void => {
      invoke<SkillRow>("skill_import_preview", { text })
        .then((preview) => {
          show({ ...view, preview, pasted: text, notice: null });
        })
        .catch((problem: unknown) => {
          show({ ...view, pasted: text, notice: String(problem) });
        });
    },
    keep: (): void => {
      invoke<SkillRow[]>("skill_import_save", { text: view.pasted })
        .then((skills) => {
          show({ skills, preview: null, pasted: "", notice: "The skill was added." });
        })
        .catch(fail);
    },
    discard: (): void => {
      show({ ...view, preview: null, pasted: "", notice: null });
    },
  };
  show(view);
  return () => {
    void invoke<SkillRow[]>("skills_list").then(listed);
  };
}

/** The update check on the Settings screen. */
function startUpdates(root: HTMLElement): () => void {
  let view: UpdateView | undefined;
  const show = (next: UpdateView): void => {
    view = next;
    renderUpdates(root, next, {
      check: () => {
        show({ ...next, checking: true, found: null });
        invoke<UpdateFound>("update_check")
          .then((found) => {
            if (view) show({ ...view, checking: false, found });
          })
          .catch(() => {
            if (view) show({ ...view, checking: false, found: { state: "failed" } });
          });
      },
      setDaily: (on) => {
        void invoke<boolean>("update_set_daily", { on }).then((daily) => {
          if (view) show({ ...view, status: { ...view.status, daily } });
        });
      },
      open: () => {
        ask("update_open");
      },
    });
  };
  return () => {
    void invoke<UpdateStatus>("update_status").then((status) => {
      show({ status, checking: false, found: view?.found ?? null });
    });
  };
}

/** What Juvo remembers: read again each time the Settings tab opens. */
function startNotes(root: HTMLElement): () => void {
  let notes: Note[] = [];
  let recent: RecentStatus = { on: false, items: [] };
  const draw = (): void => {
    const showNotes = (next: Note[]): void => {
      notes = next;
      draw();
    };
    const showRecent = (next: RecentStatus): void => {
      recent = next;
      draw();
    };
    renderNotes(
      root,
      notes,
      {
        add: (text) => {
          void invoke<Note[]>("notes_add", { text }).then(showNotes);
        },
        remove: (id) => {
          void invoke<Note[]>("notes_remove", { id }).then(showNotes);
        },
        clear: () => {
          void invoke<Note[]>("notes_clear").then(showNotes);
        },
        setRecent: (on) => {
          void invoke<RecentStatus>("recent_set", { on }).then(showRecent);
        },
        clearRecent: () => {
          void invoke<RecentStatus>("recent_clear").then(showRecent);
        },
      },
      recent,
    );
  };
  return () => {
    void Promise.all([invoke<Note[]>("notes_list"), invoke<RecentStatus>("recent_list")]).then(
      ([n, r]) => {
        notes = n;
        recent = r;
        draw();
      },
    );
  };
}

/** "What is sent, and to whom", kept in step with the chosen accounts. */
async function startSharing(root: HTMLElement): Promise<(accounts: AccountsStatus) => void> {
  let sharing = await invoke<Sharing>("sharing_status");
  let accounts: AccountsStatus = {
    using: null,
    voice: null,
    system_speech: [],
    speaks: false,
    accounts: [],
  };
  const show = (): void => {
    renderSharing(root, accounts, sharing, {
      setOnly: (only) => {
        void invoke<Sharing>("sharing_set", { only }).then((next) => {
          sharing = next;
          show();
        });
      },
      refresh: () => {
        void invoke<Sharing>("sharing_status").then((next) => {
          sharing = next;
          show();
        });
      },
    });
  };
  show();
  return (next) => {
    accounts = next;
    show();
  };
}

interface SetupHandle {
  status: () => SetupStatus;
  load: () => void;
  download: () => void;
  /** Leaves Juvo's own planner out: the user is connecting an account. */
  skipPlanner: (skip: boolean) => void;
}

/** The Setup screen: what is missing, downloads and permission requests. */
async function startSetup(root: HTMLElement): Promise<SetupHandle> {
  let view: SetupView = firstSetup(await invoke<SetupStatus>("setup_status"));
  let skipPlanner = false;
  const show = (next: SetupView): void => {
    view = next;
    const models = view.status.models.filter((m) => !skipPlanner || m.role !== "planner");
    renderSetup(root, { ...view, status: { ...view.status, models } }, actions);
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
      invoke("setup_download", { planner: !skipPlanner }).catch((problem: unknown) => {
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
  return {
    status: () => view.status,
    load,
    download: actions.download,
    skipPlanner: (skip) => {
      skipPlanner = skip;
      show(view);
    },
  };
}

/**
 * Setup as a whole. A new install is first asked who does the thinking;
 * the rest shows once that is answered.
 */
async function startFirstRun(
  choice: HTMLElement,
  wizard: HTMLElement,
  parts: {
    accounts: HTMLElement;
    voice: HTMLElement;
    needs: HTMLElement;
    sharing: HTMLElement;
    tryout: HTMLElement;
  },
  done: () => void,
): Promise<{ needed: boolean; load: () => void }> {
  const { accounts, voice, needs, sharing, tryout } = parts;
  const setup = await startSetup(needs);
  let asking = false;
  // The user said "my account" and has not connected one yet.
  let connecting = false;
  let using: string | null = null;
  // One step at a time, not everything in one long page.
  const steps: Step[] = [
    { id: "thinking", title: "Thinking", body: accounts },
    { id: "voice", title: "Voice", body: voice },
    { id: "downloads", title: "Downloads & permissions", body: needs },
    { id: "privacy", title: "Privacy", body: sharing },
    { id: "try", title: "Try it", body: tryout },
  ];
  let current = 0;
  const arrange = (): void => {
    choice.hidden = !asking;
    wizard.hidden = asking;
    if (!asking) {
      renderStepper(wizard, steps, current, {
        go: (i) => {
          current = clampStep(i, steps.length);
          arrange();
          wizard.scrollIntoView({ block: "start" });
        },
        // Back to the choice, while no account is in use yet.
        ...(using === null
          ? {
              back: () => {
                asking = true;
                arrange();
              },
            }
          : {}),
        finish: done,
      });
    }
    // An account in use needs no planner download; neither does one being connected.
    setup.skipPlanner(using !== null || connecting);
  };
  const showSharing = await startSharing(sharing).catch(() => () => undefined);
  const first = await startAccounts(accounts, voice, (status) => {
    showSharing(status);
    using = status.using;
    arrange();
    setup.load();
  });
  using = first.using;
  showSharing(first);
  asking = choiceNeeded(first, setup.status());
  renderChoice(choice, (path) => {
    asking = false;
    connecting = path === "account";
    // "Use this computer" starts with what it downloads.
    current = path === "local" ? 2 : 0;
    arrange();
    if (path === "local") setup.download();
  });
  arrange();
  return { needed: asking || setupNeeded(setup.status()), load: setup.load };
}

const TABS = ["Juvo", "Skills", "Activity", "Settings", "Setup"] as const;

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
  const skills = document.createElement("section");
  skills.setAttribute("aria-label", "Skills");
  skills.hidden = true;
  root.append(tabs, bar, skills, activity, settings, setup);
  const loadSkills = startSkills(skills);
  const choice = document.createElement("div");
  const wizard = document.createElement("div");
  const parts = {
    accounts: document.createElement("div"),
    voice: document.createElement("div"),
    needs: document.createElement("div"),
    tryout: document.createElement("div"),
    sharing: document.createElement("div"),
  };
  setup.append(choice, wizard);
  // Set once the tabs exist: "Done" on the last step goes to the bar.
  let setupDone = (): void => undefined;
  const needed = await startFirstRun(choice, wizard, parts, () => {
    setupDone();
  }).catch(() => ({
    needed: false,
    load: () => undefined,
  }));
  const loadActivity = startActivity(activity);
  const settingsBody = document.createElement("div");
  const notesBody = document.createElement("div");
  const updatesBody = document.createElement("div");
  settings.append(settingsBody, notesBody, updatesBody);
  const loadUpdates = startUpdates(updatesBody);
  const loadSettingsBody = startSettings(settingsBody, info);
  const loadNotes = startNotes(notesBody);
  const loadSettings = (): void => {
    loadSettingsBody();
    loadNotes();
    loadUpdates();
  };
  const select = (tab: string): void => {
    renderTabs(tabs, TABS, tab, select);
    bar.hidden = tab !== "Juvo";
    activity.hidden = tab !== "Activity";
    settings.hidden = tab !== "Settings";
    if (tab === "Activity") loadActivity();
    setup.hidden = tab !== "Setup";
    skills.hidden = tab !== "Skills";
    if (tab === "Skills") loadSkills();
    if (tab === "Settings") loadSettings();
    if (tab === "Setup") needed.load();
  };
  setupDone = () => {
    select("Juvo");
    // From now on Juvo lives in the menu bar: the window goes, the panel opens.
    ask("setup_done");
  };
  // A new install starts on Setup; after that, on the bar.
  select(needed.needed ? "Setup" : "Juvo");
  // The window shows itself only while Setup needs something.
  ask("main_ready", { show: needed.needed });
  // The menu-bar panel opens the window on one of its tabs.
  await listen<string>("main_tab", (event) => {
    const tab = TABS.find((t) => t === event.payload);
    if (tab) select(tab);
  });
  // Setup's "Try it" follows the same updates as the bar.
  await startBar(bar, (view) => {
    renderTryout(parts.tryout, view, {
      setMode: (mode) => {
        ask("set_mode", { mode });
      },
      ask: (text) => {
        ask("ask", { text });
      },
    });
  });
}

void boot();
