import { describe, expect, it, vi } from "vitest";
import type { AccountsStatus } from "./accounts";
import { choiceNeeded, renderChoice, type ThinkingPath } from "./choice";
import type { SetupStatus } from "./setup";

const accounts = (using: string | null): AccountsStatus => ({
  using,
  voice: null,
  system_speech: [],
  speaks: false,
  accounts: [],
});
const setup = (installed: boolean, downloading = false): SetupStatus => ({
  models: [
    { id: "ears", name: "Whisper", role: "speech_to_text", bytes: 1, installed: false },
    { id: "brain", name: "Qwen", role: "planner", bytes: 1, installed },
  ],
  permissions: [],
  downloading,
});

describe("first choice", () => {
  it("is asked only while nothing was chosen", () => {
    expect(choiceNeeded(accounts(null), setup(false))).toBe(true);
    expect(choiceNeeded(accounts("chatgpt"), setup(false))).toBe(false);
    expect(choiceNeeded(accounts(null), setup(true))).toBe(false);
    expect(choiceNeeded(accounts(null), setup(false, true))).toBe(false);
    // With an account in use the planner is not in the list at all.
    expect(choiceNeeded(accounts(null), { ...setup(false), models: [] })).toBe(false);
  });

  it("offers both paths and says what leaves the computer", () => {
    const root = document.createElement("div");
    const choose = vi.fn<(path: ThinkingPath) => void>();
    renderChoice(root, choose);
    expect(root.textContent).toContain("goes to that company");
    expect(root.textContent).toContain("Nothing leaves this computer.");
    const [account, local] = [...root.querySelectorAll("button")];
    expect(account?.textContent).toBe("Use my account");
    account?.click();
    expect(choose).toHaveBeenLastCalledWith("account");
    local?.click();
    expect(choose).toHaveBeenLastCalledWith("local");
  });
});
