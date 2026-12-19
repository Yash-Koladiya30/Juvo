/**
 * First-run setup: the models Juvo needs on this computer and the
 * permissions it needs from the system, with what is still missing.
 */

export type ModelRole = "planner" | "speech_to_text" | "wake_word";
export type Permission =
  "Microphone" | "Accessibility" | "InputMonitoring" | "ScreenRecording" | "SpeechRecognition";
export type PermissionStatus = "Granted" | "Denied" | "NotDetermined" | "NotRequired";

export interface ModelRow {
  id: string;
  name: string;
  role: ModelRole;
  bytes: number;
  installed: boolean;
}

export interface PermissionRow {
  permission: Permission;
  status: PermissionStatus;
  /** "Allow" can still show the system's question or put Juvo in its list. */
  can_ask: boolean;
}

/** Mirrors `SetupStatus` in the app. */
export interface SetupStatus {
  models: ModelRow[];
  permissions: PermissionRow[];
  downloading: boolean;
}

/** Mirrors the `setup` events sent while models download. */
export type SetupUpdate =
  | { state: "progress"; id: string; downloaded: number; total: number }
  | { state: "installed"; id: string }
  | { state: "failed"; id: string; problem: string }
  | { state: "finished" };

export interface SetupView {
  status: SetupStatus;
  /** Bytes fetched so far of the model being downloaded. */
  progress: { id: string; downloaded: number; total: number } | null;
  problem: string | null;
  /** A model arrived since the app started: it is used after a restart. */
  restartNeeded: boolean;
}

export interface SetupActions {
  download: () => void;
  cancel: () => void;
  allow: (permission: Permission) => void;
  openSettings: (permission: Permission) => void;
  refresh: () => void;
  restart: () => void;
}

export function firstSetup(status: SetupStatus): SetupView {
  return { status, progress: null, problem: null, restartNeeded: false };
}

export function nextSetup(view: SetupView, update: SetupUpdate): SetupView {
  switch (update.state) {
    case "progress":
      return {
        ...view,
        problem: null,
        status: { ...view.status, downloading: true },
        progress: { id: update.id, downloaded: update.downloaded, total: update.total },
      };
    case "installed":
      return {
        ...view,
        progress: null,
        restartNeeded: true,
        status: {
          ...view.status,
          models: view.status.models.map((m) =>
            m.id === update.id ? { ...m, installed: true } : m,
          ),
        },
      };
    case "failed":
      return { ...view, progress: null, problem: update.problem };
    case "finished":
      return { ...view, progress: null, status: { ...view.status, downloading: false } };
  }
}

/** True while a model or a permission is still missing. */
export function setupNeeded(status: SetupStatus): boolean {
  return (
    status.models.some((m) => !m.installed) ||
    status.permissions.some((p) => p.status !== "Granted" && p.status !== "NotRequired")
  );
}

/** A size people can read: "360 MB", "2.7 GB". */
export function formatBytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${String(Math.round(bytes / 1e6))} MB`;
  return `${String(Math.max(1, Math.round(bytes / 1e3)))} KB`;
}

const ROLE_TEXT: Record<ModelRole, { title: string; why: string }> = {
  speech_to_text: { title: "Hearing", why: "Turns what you say into text." },
  wake_word: { title: "Wake word", why: "Listens for “Hey Juvo”." },
  planner: { title: "Thinking", why: "Works out the steps for a request." },
};

const PERMISSION_TEXT: Record<Permission, { title: string; why: string }> = {
  Microphone: {
    title: "Microphone",
    why: "To hear your requests. Sound never leaves this computer.",
  },
  Accessibility: {
    title: "Accessibility",
    why: "To read buttons and fields, and press them for you.",
  },
  InputMonitoring: {
    title: "Input Monitoring",
    why: "To stop when you press Esc twice, pause when you take over, and talk with Fn or Right Option.",
  },
  ScreenRecording: {
    title: "Screen Recording",
    why: "To see the screen while working on a request.",
  },
  SpeechRecognition: {
    title: "Speech Recognition",
    why: "To turn what you say into text with this Mac's own recogniser, on this Mac only.",
  },
};

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(label: string, onClick: () => void, primary = false): HTMLButtonElement {
  const node = el("button", primary ? "juvo-button juvo-button-primary" : "juvo-button", label);
  node.type = "button";
  node.addEventListener("click", onClick);
  return node;
}

function row(title: string, why: string, state: string, done: boolean): HTMLLIElement {
  const item = el("li", "juvo-setup-row");
  item.dataset.done = String(done);
  const text = el("div", "juvo-setup-text");
  text.append(el("strong", "juvo-setup-name", title), el("span", "juvo-setup-why", why));
  item.append(text, el("span", "juvo-setup-state", state));
  return item;
}

function modelsSection(view: SetupView, actions: SetupActions): HTMLElement {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Models"));
  const { models, downloading } = view.status;
  const list = el("ul", "juvo-setup-list");
  for (const model of models) {
    const text = ROLE_TEXT[model.role];
    const active = view.progress?.id === model.id ? view.progress : null;
    const state = model.installed
      ? "Installed"
      : active
        ? `${formatBytes(active.downloaded)} of ${formatBytes(active.total)}`
        : formatBytes(model.bytes);
    const item = row(text.title, `${text.why} ${model.name}.`, state, model.installed);
    if (active) {
      const bar = el("progress", "juvo-setup-progress");
      bar.max = Math.max(1, active.total);
      bar.value = active.downloaded;
      bar.setAttribute("aria-label", `Downloading ${text.title}`);
      item.append(bar);
    }
    list.append(item);
  }
  section.append(list);
  const missing = models.filter((m) => !m.installed);
  const buttons = el("div", "juvo-setup-buttons");
  if (downloading) {
    buttons.append(button("Pause download", actions.cancel));
  } else if (missing.length > 0) {
    const size = formatBytes(missing.reduce((sum, m) => sum + m.bytes, 0));
    buttons.append(button(`Download (${size})`, actions.download, true));
  }
  if (view.restartNeeded && !downloading) {
    buttons.append(button("Restart Juvo to use them", actions.restart, missing.length === 0));
  }
  if (buttons.childElementCount > 0) section.append(buttons);
  if (view.problem) {
    const problem = el("p", "juvo-setup-problem", view.problem);
    problem.setAttribute("role", "alert");
    section.append(problem);
  }
  section.append(
    el(
      "p",
      "juvo-setup-note",
      "Models are downloaded once, checked, and kept on this computer. A paused download carries on where it stopped.",
    ),
  );
  return section;
}

function permissionsSection(view: SetupView, actions: SetupActions): HTMLElement {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Permissions"));
  const list = el("ul", "juvo-setup-list");
  for (const entry of view.status.permissions) {
    const { permission, status } = entry;
    const text = PERMISSION_TEXT[permission];
    const granted = status === "Granted";
    const item = row(text.title, text.why, granted ? "Allowed" : "Not allowed yet", granted);
    if (!granted) {
      const buttons = el("div", "juvo-setup-buttons");
      // The system only shows its own question once; after a plain no, the
      // user has to change it in the system's settings.
      if (entry.can_ask) {
        buttons.append(
          button(`Allow ${text.title}`, () => {
            actions.allow(permission);
          }),
        );
      }
      buttons.append(
        button(`Open settings for ${text.title}`, () => {
          actions.openSettings(permission);
        }),
      );
      item.append(buttons);
    }
    list.append(item);
  }
  section.append(list);
  const buttons = el("div", "juvo-setup-buttons");
  buttons.append(button("Check again", actions.refresh));
  // macOS uses Screen Recording and Input Monitoring only from the next
  // start, and "Later" on its "Quit & Reopen" question leaves Juvo without.
  const waiting = view.status.permissions.some(
    (p) => p.status === "Denied" || p.status === "NotDetermined",
  );
  if (waiting) buttons.append(button("Restart Juvo", actions.restart));
  section.append(
    buttons,
    el(
      "p",
      "juvo-setup-note",
      "Some permissions only take effect after Juvo is restarted. Allowed one but it still says not allowed? Restart Juvo.",
    ),
  );
  return section;
}

export function renderSetup(root: HTMLElement, view: SetupView, actions: SetupActions): void {
  const intro = el(
    "p",
    "juvo-setup-intro",
    setupNeeded(view.status)
      ? "Juvo needs a few things before it can help."
      : "Everything is ready.",
  );
  const parts: HTMLElement[] = [intro, modelsSection(view, actions)];
  if (view.status.permissions.length > 0) parts.push(permissionsSection(view, actions));
  root.replaceChildren(...parts);
}
