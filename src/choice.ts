/**
 * The first question of a new install: who does the thinking. There is no
 * hidden default: nothing is downloaded or sent until the user picks one.
 */

import type { AccountsStatus } from "./accounts";
import type { SetupStatus } from "./setup";

export type ThinkingPath = "account" | "local";

/** True until the user has an account in use or has started on the local model. */
export function choiceNeeded(accounts: AccountsStatus, setup: SetupStatus): boolean {
  if (accounts.using !== null || setup.downloading) return false;
  return setup.models.some((m) => m.role === "planner" && !m.installed);
}

function card(title: string, lines: string[], action: string, onClick: () => void): HTMLElement {
  const box = document.createElement("article");
  box.className = "juvo-choice-card";
  const heading = document.createElement("h3");
  heading.className = "juvo-choice-title";
  heading.textContent = title;
  const list = document.createElement("ul");
  list.className = "juvo-choice-lines";
  for (const line of lines) {
    const item = document.createElement("li");
    item.textContent = line;
    list.append(item);
  }
  const button = document.createElement("button");
  button.type = "button";
  button.className = "juvo-button juvo-button-primary";
  button.textContent = action;
  button.addEventListener("click", onClick);
  box.append(heading, list, button);
  return box;
}

export function renderChoice(root: HTMLElement, choose: (path: ThinkingPath) => void): void {
  const heading = document.createElement("h2");
  heading.className = "juvo-setup-heading";
  heading.textContent = "How should Juvo think?";
  const cards = document.createElement("div");
  cards.className = "juvo-choice";
  cards.append(
    card(
      "Start fast",
      [
        "Uses your ChatGPT plan, an API key, or an AI program you already run.",
        "Ready in about 2 minutes.",
        "With ChatGPT or a key, what is on the screen goes to that company.",
      ],
      "Use my account",
      () => {
        choose("account");
      },
    ),
    card(
      "Keep it private",
      [
        "Runs on this computer. Free, and works offline.",
        "One 2.7 GB download.",
        "Nothing leaves this computer.",
      ],
      "Use this computer",
      () => {
        choose("local");
      },
    ),
  );
  const note = document.createElement("p");
  note.className = "juvo-setup-note";
  note.textContent =
    "You also choose who hears you: this computer, or an account that can. Password fields are never read. You can change all of this later in Setup.";
  root.replaceChildren(heading, cards, note);
}
