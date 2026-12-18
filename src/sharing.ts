/**
 * What is sent, and to whom: said plainly in one place, with the choice to
 * limit Juvo to one app (Private Window). Built from the same facts the
 * app acts on, so it cannot say one thing while Juvo does another.
 */

import { accountTitle, type AccountsStatus } from "./accounts";

/** Mirrors `Sharing` in the app. */
export interface Sharing {
  /** The one app Juvo is limited to, or null for every app. */
  only: string | null;
  apps: { id: string; name: string }[];
}

export interface SharingActions {
  /** Limit Juvo to one app, or null for every app. */
  setOnly: (id: string | null) => void;
  /** Look again at which apps are running. */
  refresh: () => void;
}

/** One sentence per thing that leaves the computer; empty when nothing does. */
export function whatIsSent(accounts: AccountsStatus): string[] {
  const out: string[] = [];
  const thinker = accounts.accounts.find((a) => a.id === accounts.using);
  if (thinker?.cloud) {
    const picture = thinker.send_screenshots ? ", and a picture of that app" : "";
    out.push(
      `To ${accountTitle(thinker)}: your request, and the names of the buttons and fields in the app you are using${picture}.`,
    );
  }
  const hearer = accounts.accounts.find((a) => a.id === accounts.voice);
  if (hearer) {
    out.push(`To ${accountTitle(hearer)}: the recording of what you say, when you have finished.`);
  }
  return out;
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

export function renderSharing(
  root: HTMLElement,
  accounts: AccountsStatus,
  sharing: Sharing,
  actions: SharingActions,
): void {
  const section = el("section", "juvo-setup-section");
  section.append(el("h2", "juvo-setup-heading", "What is sent, and to whom"));

  const sent = whatIsSent(accounts);
  const box = el("div", "juvo-sharing-box");
  box.dataset.leaves = String(sent.length > 0);
  if (sent.length === 0) {
    box.append(
      el("p", "juvo-sharing-line", "Nothing is sent. Juvo thinks and hears on this computer."),
    );
  } else {
    for (const line of sent) box.append(el("p", "juvo-sharing-line", line));
  }
  box.append(
    el(
      "p",
      "juvo-sharing-never",
      "Never sent: what is in password fields, and Juvo's activity log.",
    ),
  );
  section.append(box);

  // Private Window: every app, or one.
  const group = el("fieldset", "juvo-sharing-scope");
  group.append(el("legend", "juvo-setup-name", "Where Juvo may look and act"));
  const option = (label: string, checked: boolean, pick: () => void): HTMLLabelElement => {
    const wrap = el("label", "juvo-setup-check");
    const radio = el("input", "");
    radio.type = "radio";
    radio.name = "juvo-sharing-scope";
    radio.checked = checked;
    radio.addEventListener("change", () => {
      if (radio.checked) pick();
    });
    wrap.append(radio, ` ${label}`);
    return wrap;
  };
  const limited = sharing.only !== null;
  // The chosen app stays in the list even when it is not running now.
  const apps = [...sharing.apps];
  if (sharing.only !== null && !apps.some((a) => a.id === sharing.only)) {
    apps.unshift({ id: sharing.only, name: `${sharing.only} (not running)` });
  }
  group.append(
    option("In any app I am using", !limited, () => {
      actions.setOnly(null);
    }),
    option("Only in one app (Private Window)", limited, () => {
      const first = apps[0];
      if (first) actions.setOnly(first.id);
      else actions.refresh();
    }),
  );
  if (limited) {
    const row = el("div", "juvo-setup-buttons");
    const select = el("select", "juvo-field");
    select.setAttribute("aria-label", "The one app Juvo may use");
    for (const app of apps) {
      const item = el("option", "", app.name);
      item.value = app.id;
      item.selected = app.id === sharing.only;
      select.append(item);
    }
    select.addEventListener("change", () => {
      actions.setOnly(select.value);
    });
    const again = el("button", "juvo-button", "Look for apps again");
    again.type = "button";
    again.addEventListener("click", actions.refresh);
    row.append(select, again);
    group.append(row);
  }
  section.append(
    group,
    el(
      "p",
      "juvo-setup-note",
      limited
        ? "Juvo cannot see or touch any other app. A request about another app is refused."
        : "Juvo works in the app that is in front when you ask.",
    ),
  );
  root.replaceChildren(section);
}
