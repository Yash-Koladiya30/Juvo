/**
 * Who does the thinking: Juvo's own model on this computer, or a model the
 * user already has (their ChatGPT plan, an API key, a program running on
 * this computer). API keys are sent to the app once and never come back.
 */

export type SpeechLanguage = "english" | "hindi";

/** `voice` when the computer's own recogniser hears. */
export const SYSTEM_SPEECH = "system";

export type AccountKind =
  | "chat_gpt"
  | "codex"
  | "anthropic"
  | "open_ai"
  | "gemini"
  | "ollama"
  | "lm_studio"
  | "open_ai_compatible";

/** Mirrors `AccountRow` in the app. */
export interface AccountRow {
  id: string;
  kind: AccountKind;
  name: string | null;
  connected: boolean;
  email: string | null;
  model: string | null;
  send_screenshots: boolean;
  cloud: boolean;
  /** The program it needs (Codex) is not on this computer. */
  missing?: boolean;
  /** Connected on the service's own page, not by typing a key. */
  sign_in: boolean;
  /** It can also turn speech into text. */
  speech: boolean;
}

export interface AccountsStatus {
  /** The account that plans, or null for Juvo's own model. */
  using: string | null;
  /**
   * Who turns speech into text: an account, "system" for the computer's
   * own recogniser, or null for Juvo's model on this computer.
   */
  voice: string | null;
  /** The user's languages the computer's own recogniser knows on device. */
  system_speech: SpeechLanguage[];
  /** Results and questions are also said out loud. */
  speaks: boolean;
  accounts: AccountRow[];
}

export type AccountsUpdate = { state: "signed_in" } | { state: "sign_in_failed"; problem: string };

export interface AccountsView {
  status: AccountsStatus;
  /** Models each connected account offers, once asked. */
  models: Record<string, string[] | undefined>;
  /** The model picked in each list, before "Use this". */
  picked: Record<string, string | undefined>;
  /** The account something is being done with, or "find". */
  busy: string | null;
  problem: string | null;
  /** The voice was changed: Juvo uses that after a restart. */
  voiceChanged: boolean;
  /** Live: Juvo takes anything said as a request, with no wake word. */
  live: boolean;
  /** The one service whose API key field is open; the others show a button. */
  keyOpen: string | null;
}

export interface AccountsActions {
  useLocal: () => void;
  signIn: (id: string) => void;
  signOut: () => void;
  saveKey: (id: string, key: string) => void;
  removeKey: (id: string) => void;
  pick: (id: string, model: string) => void;
  use: (id: string, model: string) => void;
  setScreenshots: (id: string, send: boolean) => void;
  find: () => void;
  /** Who turns speech into text: an account, or null for this computer. */
  setVoice: (id: string | null) => void;
  restart: () => void;
  /** Spoken replies on or off. */
  setSpeaks: (on: boolean) => void;
  /** Says one line in the voice Juvo would use. */
  sample: () => void;
  /** Live on or off. */
  setLive: (on: boolean) => void;
  /** Opens one service's API key field, or with null closes it. */
  openKey: (id: string | null) => void;
  /** Opens OpenAI's page about Codex. */
  getCodex: () => void;
}

export function firstAccounts(status: AccountsStatus): AccountsView {
  return {
    status,
    models: {},
    picked: {},
    busy: null,
    problem: null,
    voiceChanged: false,
    live: false,
    keyOpen: null,
  };
}

const KIND_TEXT: Record<AccountKind, { title: string; why: string }> = {
  chat_gpt: { title: "ChatGPT plan", why: "Sign in on OpenAI's page. Your plan pays." },
  codex: {
    title: "ChatGPT through Codex",
    why: "Your ChatGPT plan through the Codex app on this computer, which keeps its own sign-in. The ChatGPT plan above is the better way.",
  },
  anthropic: { title: "Claude", why: "With an Anthropic API key." },
  open_ai: { title: "OpenAI", why: "With an OpenAI API key." },
  gemini: { title: "Gemini", why: "With a Google Gemini API key." },
  ollama: { title: "Ollama", why: "Already running on this computer." },
  lm_studio: { title: "LM Studio", why: "Already running on this computer." },
  open_ai_compatible: { title: "Local server", why: "Already running on this computer." },
};

function accountWhy(row: AccountRow): string {
  // Named services of the "any server" kind: OpenRouter signs in, others take a key.
  if (row.cloud && row.kind === "open_ai_compatible") {
    return row.sign_in
      ? "One sign-in for Claude, Gemini, GPT and more. Your OpenRouter credits pay."
      : `With a ${accountTitle(row)} API key.`;
  }
  return KIND_TEXT[row.kind].why;
}

export function accountTitle(row: AccountRow): string {
  return row.name ?? KIND_TEXT[row.kind].title;
}

/** The model to offer first: the picked one, the saved one, else the first. */
export function shownModel(view: AccountsView, row: AccountRow): string | null {
  const offered = view.models[row.id] ?? [];
  const wanted = view.picked[row.id] ?? row.model;
  if (wanted && (offered.length === 0 || offered.includes(wanted))) return wanted;
  return offered[0] ?? null;
}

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

function row(title: string, why: string, state: string, inUse: boolean): HTMLLIElement {
  const item = el("li", "juvo-setup-row");
  item.dataset.done = String(inUse);
  const text = el("div", "juvo-setup-text");
  text.append(el("strong", "juvo-setup-name", title), el("span", "juvo-setup-why", why));
  item.append(text, el("span", "juvo-setup-state", state));
  return item;
}

function keyForm(account: AccountRow, busy: boolean, actions: AccountsActions): HTMLElement {
  const title = accountTitle(account);
  const form = el("form", "juvo-setup-buttons");
  const input = el("input", "juvo-field");
  input.type = "password";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.placeholder = "API key";
  input.setAttribute("aria-label", `API key for ${title}`);
  const save = el("button", "juvo-button", busy ? "Checking…" : `Save key for ${title}`);
  save.type = "submit";
  save.disabled = busy;
  form.append(input, save);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const key = input.value.trim();
    if (key) actions.saveKey(account.id, key);
  });
  return form;
}

function connected(view: AccountsView, account: AccountRow, actions: AccountsActions): HTMLElement {
  const title = accountTitle(account);
  const inUse = view.status.using === account.id;
  const controls = el("div", "juvo-setup-buttons");
  const offered = view.models[account.id];
  const shown = shownModel(view, account);
  if (offered && offered.length > 0) {
    const select = el("select", "juvo-field");
    select.setAttribute("aria-label", `Model for ${title}`);
    for (const model of offered) {
      const option = el("option", "", model);
      option.value = model;
      option.selected = model === shown;
      select.append(option);
    }
    select.addEventListener("change", () => {
      actions.pick(account.id, select.value);
    });
    controls.append(select);
  }
  if (shown && !(inUse && shown === account.model)) {
    controls.append(
      button(
        `Use ${title}`,
        () => {
          actions.use(account.id, shown);
        },
        true,
      ),
    );
  }
  if (account.kind === "chat_gpt") {
    controls.append(button("Sign out of ChatGPT", actions.signOut));
  } else if (account.kind === "codex") {
    // Codex keeps its own sign-in: signing out is done in Codex.
  } else if (account.cloud) {
    controls.append(
      button(`Remove key for ${title}`, () => {
        actions.removeKey(account.id);
      }),
    );
  }
  const label = el("label", "juvo-setup-check");
  const box = el("input", "");
  box.type = "checkbox";
  box.checked = account.send_screenshots;
  box.addEventListener("change", () => {
    actions.setScreenshots(account.id, box.checked);
  });
  label.append(box, ` Send screenshots to ${title}`);
  controls.append(label);
  return controls;
}

function accountRow(
  view: AccountsView,
  account: AccountRow,
  actions: AccountsActions,
): HTMLElement {
  const inUse = view.status.using === account.id;
  const busy = view.busy === account.id;
  const state = inUse
    ? `In use: ${account.model ?? ""}`.trim()
    : account.missing
      ? "Not installed"
      : account.connected
        ? (account.email ?? "Connected")
        : "Not connected";
  const item = row(accountTitle(account), accountWhy(account), state, inUse);
  if (account.missing) {
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(button("Get Codex", actions.getCodex));
    item.append(buttons);
  } else if (account.connected) {
    item.append(connected(view, account, actions));
  } else if (account.sign_in) {
    const buttons = el("div", "juvo-setup-buttons");
    const label =
      account.kind === "chat_gpt"
        ? "Continue with ChatGPT"
        : account.kind === "codex"
          ? "Sign in to Codex"
          : `Sign in with ${accountTitle(account)}`;
    const signIn = button(busy ? "Waiting for your browser…" : label, () => {
      actions.signIn(account.id);
    });
    signIn.disabled = busy;
    buttons.append(signIn);
    item.append(buttons);
  } else if (account.cloud) {
    // One key field at a time keeps the list short.
    if (view.keyOpen === account.id || busy) {
      item.append(keyForm(account, busy, actions));
    } else {
      const buttons = el("div", "juvo-setup-buttons");
      buttons.append(
        button(`Add a key for ${accountTitle(account)}`, () => {
          actions.openKey(account.id);
        }),
      );
      item.append(buttons);
    }
  }
  return item;
}

const LANGUAGE_NAMES: Record<SpeechLanguage, string> = { english: "English", hindi: "Hindi" };

/** "English", "English and Hindi". */
export function languageList(languages: readonly SpeechLanguage[]): string {
  return languages.map((l) => LANGUAGE_NAMES[l]).join(" and ");
}

/**
 * Who hears: the computer's own recogniser, Juvo's model on this computer,
 * or an account that can.
 */
function voiceSection(view: AccountsView, actions: AccountsActions): HTMLElement {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Who hears you"));
  const list = el("ul", "juvo-setup-list");
  const { voice, accounts } = view.status;
  const systemLanguages = view.status.system_speech;
  if (systemLanguages.length > 0 || voice === SYSTEM_SPEECH) {
    const inUse = voice === SYSTEM_SPEECH;
    const mac = row(
      "This Mac's own speech",
      `No download, stays on this Mac. Hears ${languageList(systemLanguages) || "no language you speak"}.`,
      inUse ? "In use" : "",
      inUse,
    );
    if (!inUse && systemLanguages.length > 0) {
      const buttons = el("div", "juvo-setup-buttons");
      buttons.append(
        button("Hear with this Mac", () => {
          actions.setVoice(SYSTEM_SPEECH);
        }),
      );
      mac.append(buttons);
    }
    list.append(mac);
  }
  const local = voice === null;
  const own = row(
    "Juvo's speech model",
    "Private, works offline, also hears Hindi. Needs a 360 MB download.",
    local ? "In use" : "",
    local,
  );
  if (!local) {
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(
      button("Hear with Juvo's model", () => {
        actions.setVoice(null);
      }),
    );
    own.append(buttons);
  }
  list.append(own);
  const able = accounts.filter((a) => a.speech || a.id === voice);
  for (const account of able) {
    const title = accountTitle(account);
    const inUse = voice === account.id;
    const item = row(
      `Through ${title}`,
      `No download. What you say goes to ${title}, once you have finished speaking.`,
      inUse ? "In use" : "",
      inUse,
    );
    if (!inUse) {
      const buttons = el("div", "juvo-setup-buttons");
      buttons.append(
        button(`Hear through ${title}`, () => {
          actions.setVoice(account.id);
        }),
      );
      item.append(buttons);
    }
    list.append(item);
  }
  section.append(list);

  // Spoken replies: off unless the user wants them.
  const speak = el("div", "juvo-setup-buttons");
  const label = el("label", "juvo-setup-check");
  const box = el("input", "");
  box.type = "checkbox";
  box.checked = view.status.speaks;
  box.addEventListener("change", () => {
    actions.setSpeaks(box.checked);
  });
  label.append(box, " Also say results and questions out loud");
  speak.append(label, button("Hear a sample", actions.sample));
  section.append(speak);

  // Live: no wake word and no key; everything said is a request.
  const live = el("div", "juvo-setup-buttons");
  const liveLabel = el("label", "juvo-setup-check");
  const liveBox = el("input", "");
  liveBox.type = "checkbox";
  liveBox.checked = view.live;
  liveBox.addEventListener("change", () => {
    actions.setLive(liveBox.checked);
  });
  liveLabel.append(liveBox, " Live: keep listening, no “Hey Juvo” needed");
  live.append(liveLabel);
  section.append(live);
  if (view.live) {
    section.append(
      el(
        "p",
        "juvo-setup-note",
        "Live is on: anything Juvo hears is taken as a request, also other people and videos. It still asks before anything risky, and “Juvo, stop” still stops it. Live stays on, also after a restart, until you switch it off here or in Juvo's menu-bar panel.",
      ),
    );
  }
  if (view.voiceChanged) {
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(button("Restart Juvo to use this", actions.restart, true));
    section.append(buttons);
  }
  section.append(
    el(
      "p",
      "juvo-setup-note",
      able.length === 0
        ? "Only an OpenAI key or OpenRouter can hear for Juvo. A ChatGPT plan and Claude cannot take sound, so with those Juvo hears on this computer, or you type."
        : "“Hey Juvo” is always listened for on this computer. Nothing you say is saved.",
    ),
    el(
      "p",
      "juvo-setup-note",
      "Juvo speaks with your computer's own voice: nothing is downloaded or sent for that. Answers are always written in the bar too.",
    ),
  );
  return section;
}

/**
 * Draws who does the thinking into `root`, and who hears the user into
 * `voiceRoot`, or into `root` as well when there is no separate place.
 */
export function renderAccounts(
  root: HTMLElement,
  view: AccountsView,
  actions: AccountsActions,
  voiceRoot?: HTMLElement,
): void {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "Who does the thinking"));
  const list = el("ul", "juvo-setup-list");
  const local = view.status.using === null;
  const own = row(
    "On this computer",
    "Private and free, works offline. Needs a 2.7 GB download.",
    local ? "In use" : "",
    local,
  );
  if (!local) {
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(button("Use this computer", actions.useLocal));
    own.append(buttons);
  }
  list.append(own, ...view.status.accounts.map((a) => accountRow(view, a, actions)));
  section.append(list);
  const buttons = el("div", "juvo-setup-buttons");
  const find = button(
    view.busy === "find" ? "Looking…" : "Look for AI programs on this computer",
    actions.find,
  );
  find.disabled = view.busy === "find";
  buttons.append(find);
  section.append(buttons);
  if (view.problem) {
    const problem = el("p", "juvo-setup-problem", view.problem);
    problem.setAttribute("role", "alert");
    section.append(problem);
  }
  const used = view.status.accounts.find((a) => a.id === view.status.using);
  section.append(
    el(
      "p",
      "juvo-setup-note",
      used?.cloud
        ? `Your requests and what is on the screen go to ${accountTitle(used)}. Password fields are never sent. Your voice stays on this computer.`
        : "Nothing leaves this computer. Claude and Gemini plans cannot be used by other apps: use an API key, or OpenRouter.",
    ),
  );
  if (voiceRoot) {
    root.replaceChildren(section);
    voiceRoot.replaceChildren(voiceSection(view, actions));
  } else {
    root.replaceChildren(section, voiceSection(view, actions));
  }
}
