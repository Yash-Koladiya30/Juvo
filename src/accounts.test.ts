import { describe, expect, it, vi } from "vitest";
import {
  firstAccounts,
  languageList,
  renderAccounts,
  shownModel,
  SYSTEM_SPEECH,
  type AccountRow,
  type AccountsActions,
  type AccountsStatus,
  type AccountsView,
} from "./accounts";

function account(over: Partial<AccountRow> & Pick<AccountRow, "id" | "kind">): AccountRow {
  return {
    name: null,
    connected: false,
    email: null,
    model: null,
    send_screenshots: true,
    cloud: true,
    sign_in: over.kind === "chat_gpt",
    speech: false,
    ...over,
  };
}

function status(over: Partial<AccountsStatus> = {}): AccountsStatus {
  return {
    using: null,
    voice: null,
    system_speech: [],
    speaks: false,
    accounts: [
      account({ id: "chatgpt", kind: "chat_gpt" }),
      account({ id: "anthropic", kind: "anthropic" }),
    ],
    ...over,
  };
}

function draw(view: AccountsView) {
  const root = document.createElement("div");
  const actions: AccountsActions = {
    useLocal: vi.fn(),
    signIn: vi.fn(),
    signOut: vi.fn(),
    saveKey: vi.fn(),
    removeKey: vi.fn(),
    pick: vi.fn(),
    use: vi.fn(),
    setScreenshots: vi.fn(),
    find: vi.fn(),
    setVoice: vi.fn(),
    restart: vi.fn(),
    setSpeaks: vi.fn(),
    sample: vi.fn(),
    setLive: vi.fn(),
    openKey: vi.fn(),
    getCodex: vi.fn(),
  };
  renderAccounts(root, view, actions);
  const labels = (): string[] => [...root.querySelectorAll("button")].map((b) => b.textContent);
  const press = (label: string): void => {
    const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
    if (!found) throw new Error(`no button "${label}"`);
    found.click();
  };
  return { root, actions, labels, press };
}

describe("accounts", () => {
  it("starts on this computer and says nothing leaves it", () => {
    const { root, labels, actions, press } = draw(firstAccounts(status()));
    expect(root.querySelector('[data-done="true"] .juvo-setup-name')?.textContent).toBe(
      "On this computer",
    );
    expect(root.textContent).toContain("Nothing leaves this computer.");
    expect(labels()).not.toContain("Use this computer");
    press("Continue with ChatGPT");
    expect(actions.signIn).toHaveBeenCalledWith("chatgpt");
    press("Look for AI programs on this computer");
    expect(actions.find).toHaveBeenCalledOnce();
  });

  it("opens one key field at a time, on request", () => {
    const closed = draw(firstAccounts(status()));
    expect(closed.root.querySelector('input[type="password"]')).toBeNull();
    closed.press("Add a key for Claude");
    expect(closed.actions.openKey).toHaveBeenCalledWith("anthropic");
  });

  it("takes an API key in a hidden field and never shows a stored one", () => {
    const { root, actions } = draw({ ...firstAccounts(status()), keyOpen: "anthropic" });
    expect(root.querySelectorAll('input[type="password"]')).toHaveLength(1);
    const input = root.querySelector<HTMLInputElement>('input[aria-label="API key for Claude"]');
    expect(input?.type).toBe("password");
    expect(input?.value).toBe("");
    const form = input?.closest("form");
    form?.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(actions.saveKey).not.toHaveBeenCalled();
    if (input) input.value = "  secret-key  ";
    form?.dispatchEvent(new Event("submit", { cancelable: true }));
    expect(actions.saveKey).toHaveBeenCalledWith("anthropic", "secret-key");
  });

  it("offers a connected account's models and uses the picked one", () => {
    const view: AccountsView = {
      ...firstAccounts(
        status({
          accounts: [account({ id: "anthropic", kind: "anthropic", connected: true })],
        }),
      ),
      models: { anthropic: ["small", "large"] },
      picked: { anthropic: "large" },
    };
    const { root, actions, press, labels } = draw(view);
    const select = root.querySelector<HTMLSelectElement>("select");
    expect(select?.value).toBe("large");
    press("Use Claude");
    expect(actions.use).toHaveBeenCalledWith("anthropic", "large");
    expect(labels()).toContain("Remove key for Claude");
    expect(root.querySelector('input[type="password"]')).toBeNull();
  });

  it("shows where requests go while an account is in use", () => {
    const view: AccountsView = {
      ...firstAccounts(
        status({
          using: "chatgpt",
          accounts: [
            account({
              id: "chatgpt",
              kind: "chat_gpt",
              connected: true,
              email: "me@example.com",
              model: "plan-model",
            }),
          ],
        }),
      ),
      models: { chatgpt: ["plan-model", "other"] },
    };
    const { root, actions, press, labels } = draw(view);
    expect(root.textContent).toContain("In use: plan-model");
    expect(root.textContent).toContain("go to ChatGPT plan");
    // Already in use with this model: nothing to switch to.
    expect(labels()).not.toContain("Use ChatGPT plan");
    press("Use this computer");
    expect(actions.useLocal).toHaveBeenCalledOnce();
    press("Sign out of ChatGPT");
    expect(actions.signOut).toHaveBeenCalledOnce();
    const box = root.querySelector<HTMLInputElement>('input[type="checkbox"]');
    if (box) {
      box.checked = false;
      box.dispatchEvent(new Event("change"));
    }
    expect(actions.setScreenshots).toHaveBeenCalledWith("chatgpt", false);
  });

  it("lists a program found on this computer by its name, with no key", () => {
    const found = account({
      id: "ollama",
      kind: "ollama",
      name: "Ollama",
      connected: true,
      cloud: false,
    });
    const view: AccountsView = {
      ...firstAccounts(status({ accounts: [found] })),
      models: { ollama: ["llava"] },
    };
    const { labels, root } = draw(view);
    expect(labels()).toContain("Use Ollama");
    expect(labels()).not.toContain("Remove key for Ollama");
    expect(root.textContent).toContain("Nothing leaves this computer.");
  });

  it("falls back to the first offered model when the saved one is gone", () => {
    const row = account({ id: "gemini", kind: "gemini", connected: true, model: "old" });
    const view = { ...firstAccounts(status({ accounts: [row] })), models: { gemini: ["new"] } };
    expect(shownModel(view, row)).toBe("new");
    expect(shownModel(firstAccounts(status({ accounts: [row] })), row)).toBe("old");
  });

  it("shows a problem and the waiting state", () => {
    const view: AccountsView = {
      ...firstAccounts(status()),
      busy: "chatgpt",
      problem: "That key did not work.",
    };
    const { root, labels } = draw(view);
    expect(root.querySelector('[role="alert"]')?.textContent).toBe("That key did not work.");
    expect(labels()).toContain("Waiting for your browser…");
  });

  it("offers OpenRouter as a sign-in, with no key field", () => {
    const router = account({
      id: "openai_compatible.abc",
      kind: "open_ai_compatible",
      name: "OpenRouter",
      sign_in: true,
    });
    const { root, actions, press } = draw(firstAccounts(status({ accounts: [router] })));
    expect(root.textContent).toContain("Your OpenRouter credits pay.");
    expect(root.querySelector('input[type="password"]')).toBeNull();
    press("Sign in with OpenRouter");
    expect(actions.signIn).toHaveBeenCalledWith("openai_compatible.abc");
  });

  it("hears on this computer unless an account that can is chosen", () => {
    const { root, labels } = draw(firstAccounts(status()));
    expect(root.textContent).toContain("Who hears you");
    // Neither a ChatGPT plan nor Claude can take sound.
    expect(labels().some((l) => l.startsWith("Hear through"))).toBe(false);
    expect(root.textContent).toContain("cannot take sound");
  });

  it("offers the voice through an account that can hear, and says where it goes", () => {
    const openai = account({ id: "openai", kind: "open_ai", connected: true, speech: true });
    const { root, actions, press } = draw(firstAccounts(status({ accounts: [openai] })));
    expect(root.textContent).toContain("What you say goes to OpenAI");
    press("Hear through OpenAI");
    expect(actions.setVoice).toHaveBeenCalledWith("openai");
  });

  it("shows the voice in use, the way back, and the restart it needs", () => {
    const openai = account({ id: "openai", kind: "open_ai", connected: true, speech: true });
    const view: AccountsView = {
      ...firstAccounts(status({ voice: "openai", accounts: [openai] })),
      voiceChanged: true,
    };
    const { actions, press, labels } = draw(view);
    expect(labels()).not.toContain("Hear through OpenAI");
    press("Hear with Juvo's model");
    expect(actions.setVoice).toHaveBeenCalledWith(null);
    press("Restart Juvo to use this");
    expect(actions.restart).toHaveBeenCalledOnce();
  });

  it("offers this Mac's own speech where the Mac knows a language on device", () => {
    const mac = draw(firstAccounts(status({ system_speech: ["english"] })));
    expect(mac.root.textContent).toContain("This Mac's own speech");
    expect(mac.root.textContent).toContain("No download, stays on this Mac. Hears English.");
    mac.press("Hear with this Mac");
    expect(mac.actions.setVoice).toHaveBeenCalledWith(SYSTEM_SPEECH);

    // In use: no button for it, and the way back to Juvo's model.
    const using = draw(firstAccounts(status({ voice: SYSTEM_SPEECH, system_speech: ["english"] })));
    expect(using.labels()).not.toContain("Hear with this Mac");
    using.press("Hear with Juvo's model");
    expect(using.actions.setVoice).toHaveBeenCalledWith(null);

    // Windows, or a Mac without such languages: not offered.
    const none = draw(firstAccounts(status()));
    expect(none.root.textContent).not.toContain("This Mac's own speech");
  });

  it("names the languages", () => {
    expect(languageList(["english"])).toBe("English");
    expect(languageList(["english", "hindi"])).toBe("English and Hindi");
    expect(languageList([])).toBe("");
  });

  it("offers Codex: to get it, to sign in to it, and never a key or a sign-out", () => {
    const codex = account({ id: "codex", kind: "codex", cloud: true, sign_in: true });
    const missing = draw(firstAccounts(status({ accounts: [{ ...codex, missing: true }] })));
    expect(missing.root.textContent).toContain("Not installed");
    missing.press("Get Codex");
    expect(missing.actions.getCodex).toHaveBeenCalledOnce();

    const here = draw(firstAccounts(status({ accounts: [codex] })));
    here.press("Sign in to Codex");
    expect(here.actions.signIn).toHaveBeenCalledWith("codex");
    expect(here.root.textContent).toContain("The ChatGPT plan above is the better way.");

    const signedIn = draw(
      firstAccounts(status({ accounts: [{ ...codex, connected: true, email: "a@b.c" }] })),
    );
    expect(signedIn.labels().some((l) => l.includes("Sign out") || l.includes("key"))).toBe(false);
  });

  it("names a key-only service by its own name", () => {
    const deepseek = account({
      id: "openai_compatible.d",
      kind: "open_ai_compatible",
      name: "DeepSeek",
    });
    const { root } = draw(firstAccounts(status({ accounts: [deepseek] })));
    expect(root.textContent).toContain("With a DeepSeek API key.");
    expect(root.textContent).toContain("Add a key for DeepSeek");
  });

  it("keeps spoken replies off until asked, with a sample to hear first", () => {
    const { root, actions, press } = draw(firstAccounts(status()));
    const box = [...root.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].find((b) =>
      b.parentElement?.textContent.includes("out loud"),
    );
    expect(box?.checked).toBe(false);
    if (box) {
      box.checked = true;
      box.dispatchEvent(new Event("change"));
    }
    expect(actions.setSpeaks).toHaveBeenCalledWith(true);
    press("Hear a sample");
    expect(actions.sample).toHaveBeenCalledOnce();
    expect(root.textContent).toContain("your computer's own voice");
  });

  it("keeps Live off until asked, and warns what it hears while it is on", () => {
    const off = draw(firstAccounts(status()));
    const find = (root: HTMLElement) =>
      [...root.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].find((b) =>
        b.parentElement?.textContent.includes("Live"),
      );
    const box = find(off.root);
    expect(box?.checked).toBe(false);
    expect(off.root.textContent).not.toContain("Live is on");
    if (box) {
      box.checked = true;
      box.dispatchEvent(new Event("change"));
    }
    expect(off.actions.setLive).toHaveBeenCalledWith(true);
    const on = draw({ ...firstAccounts(status()), live: true });
    expect(find(on.root)?.checked).toBe(true);
    expect(on.root.textContent).toContain("also other people and videos");
  });
});
