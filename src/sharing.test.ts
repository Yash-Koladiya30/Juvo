import { describe, expect, it, vi } from "vitest";
import type { AccountRow, AccountsStatus } from "./accounts";
import { renderSharing, whatIsSent, type Sharing } from "./sharing";

function account(over: Partial<AccountRow> & Pick<AccountRow, "id" | "kind">): AccountRow {
  return {
    name: null,
    connected: true,
    email: null,
    model: "m",
    send_screenshots: true,
    cloud: true,
    sign_in: false,
    speech: false,
    ...over,
  };
}

const local: AccountsStatus = {
  using: null,
  voice: null,
  system_speech: [],
  speaks: false,
  accounts: [],
};
const openai = account({ id: "openai", kind: "open_ai", speech: true });
const apps: Sharing = {
  only: null,
  apps: [
    { id: "com.mail", name: "Mail" },
    { id: "com.notes", name: "Notes" },
  ],
};

function draw(accounts: AccountsStatus, sharing: Sharing) {
  const root = document.createElement("div");
  const actions = { setOnly: vi.fn<(id: string | null) => void>(), refresh: vi.fn() };
  renderSharing(root, accounts, sharing, actions);
  return { root, actions };
}

describe("what is sent", () => {
  it("is nothing while Juvo thinks and hears on this computer", () => {
    expect(whatIsSent(local)).toEqual([]);
    const { root } = draw(local, apps);
    expect(root.textContent).toContain("Nothing is sent.");
    expect(root.querySelector<HTMLElement>(".juvo-sharing-box")?.dataset.leaves).toBe("false");
    expect(root.textContent).toContain("Never sent: what is in password fields");
  });

  it("names the company and what goes to it", () => {
    const sent = whatIsSent({
      using: "openai",
      voice: "openai",
      system_speech: [],
      speaks: false,
      accounts: [openai],
    });
    expect(sent).toHaveLength(2);
    expect(sent[0]).toContain("To OpenAI: your request");
    expect(sent[0]).toContain("a picture of that app");
    expect(sent[1]).toContain("the recording of what you say");
  });

  it("leaves the picture out when screenshots are switched off", () => {
    const quiet = { ...openai, send_screenshots: false };
    const sent = whatIsSent({
      using: "openai",
      voice: null,
      system_speech: [],
      speaks: false,
      accounts: [quiet],
    });
    expect(sent).toHaveLength(1);
    expect(sent[0]).not.toContain("picture");
  });

  it("says nothing leaves for a program on this computer", () => {
    const ollama = account({ id: "ollama", kind: "ollama", cloud: false });
    expect(
      whatIsSent({
        using: "ollama",
        voice: null,
        system_speech: [],
        speaks: false,
        accounts: [ollama],
      }),
    ).toEqual([]);
  });
});

describe("Private Window", () => {
  it("starts on any app and limits to the first running app when asked", () => {
    const { root, actions } = draw(local, apps);
    const [any, one] = [...root.querySelectorAll<HTMLInputElement>('input[type="radio"]')];
    expect(any?.checked).toBe(true);
    expect(root.querySelector("select")).toBeNull();
    if (one) {
      one.checked = true;
      one.dispatchEvent(new Event("change"));
    }
    expect(actions.setOnly).toHaveBeenCalledWith("com.mail");
  });

  it("shows the chosen app, lets it be changed, and can be lifted", () => {
    const { root, actions } = draw(local, { ...apps, only: "com.notes" });
    const select = root.querySelector<HTMLSelectElement>("select");
    expect(select?.value).toBe("com.notes");
    expect(root.textContent).toContain("cannot see or touch any other app");
    if (select) {
      select.value = "com.mail";
      select.dispatchEvent(new Event("change"));
    }
    expect(actions.setOnly).toHaveBeenCalledWith("com.mail");
    const any = root.querySelector<HTMLInputElement>('input[type="radio"]');
    if (any) {
      any.checked = true;
      any.dispatchEvent(new Event("change"));
    }
    expect(actions.setOnly).toHaveBeenLastCalledWith(null);
  });

  it("keeps a chosen app that is not running in the list", () => {
    const { root } = draw(local, { ...apps, only: "com.gone" });
    const select = root.querySelector<HTMLSelectElement>("select");
    expect(select?.value).toBe("com.gone");
    expect(select?.options[0]?.textContent).toBe("com.gone (not running)");
  });

  it("looks for apps when none are known yet", () => {
    const { root, actions } = draw(local, { only: null, apps: [] });
    const one = [...root.querySelectorAll<HTMLInputElement>('input[type="radio"]')][1];
    if (one) {
      one.checked = true;
      one.dispatchEvent(new Event("change"));
    }
    expect(actions.setOnly).not.toHaveBeenCalled();
    expect(actions.refresh).toHaveBeenCalledOnce();
  });
});
