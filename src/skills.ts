/**
 * The user's skills: tasks Juvo did once and can do again on request.
 * Every skill shows the phrases that start it and each of its steps in
 * words, so nothing a skill does is hidden. A skill from someone else is
 * shown the same way before it is kept, and never runs by itself.
 */

/** Mirrors `SkillRow` in the app. */
export interface SkillRow {
  id: string;
  name: string;
  phrases: string[];
  steps: string[];
}

export interface SkillsView {
  skills: SkillRow[];
  /** A skill someone gave the user, read but not yet kept. */
  preview: SkillRow | null;
  /** The text of that skill, as pasted. */
  pasted: string;
  /** Something to tell the user: where an export went, or what went wrong. */
  notice: string | null;
}

export const emptySkills: SkillsView = { skills: [], preview: null, pasted: "", notice: null };

export interface SkillsActions {
  run: (id: string) => void;
  rename: (id: string, name: string) => void;
  setPhrases: (id: string, phrases: string[]) => void;
  remove: (id: string) => void;
  exportSkill: (id: string) => void;
  /** Reads pasted text as a skill, to show it. */
  review: (text: string) => void;
  /** Keeps the skill that is being shown. */
  keep: () => void;
  discard: () => void;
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

function button(label: string, onClick: () => void, kind = ""): HTMLButtonElement {
  const node = el("button", `juvo-button ${kind}`.trim(), label);
  node.type = "button";
  node.addEventListener("click", onClick);
  return node;
}

function stepsList(steps: string[]): HTMLOListElement {
  const list = el("ol", "juvo-skill-steps");
  for (const step of steps) list.append(el("li", "", step));
  return list;
}

function skillCard(skill: SkillRow, actions: SkillsActions): HTMLElement {
  const card = el("article", "juvo-skill");
  const name = el("input", "juvo-field juvo-skill-name");
  name.type = "text";
  name.value = skill.name;
  name.maxLength = 60;
  name.setAttribute("aria-label", `Name of the skill ${skill.name}`);
  name.addEventListener("change", () => {
    const next = name.value.trim();
    if (next && next !== skill.name) actions.rename(skill.id, next);
    else name.value = skill.name;
  });

  const phrases = el("textarea", "juvo-field juvo-skill-phrases");
  phrases.rows = Math.max(2, skill.phrases.length);
  phrases.value = skill.phrases.join("\n");
  phrases.setAttribute("aria-label", `What you say to start ${skill.name}, one per line`);
  phrases.addEventListener("change", () => {
    const next = phrases.value
      .split("\n")
      .map((p) => p.trim())
      .filter((p) => p.length > 0);
    // A skill nobody can start is no use: keep the old phrases then.
    if (next.length > 0) actions.setPhrases(skill.id, next);
    else phrases.value = skill.phrases.join("\n");
  });

  const details = el("details", "juvo-skill-details");
  details.append(el("summary", "", `${String(skill.steps.length)} steps`), stepsList(skill.steps));

  const buttons = el("div", "juvo-setup-buttons");
  buttons.append(
    button(
      `Run ${skill.name}`,
      () => {
        actions.run(skill.id);
      },
      "juvo-button-primary",
    ),
    button(`Export ${skill.name}`, () => {
      actions.exportSkill(skill.id);
    }),
    button(
      `Delete ${skill.name}`,
      () => {
        actions.remove(skill.id);
      },
      "juvo-button-danger",
    ),
  );
  card.append(
    name,
    el("p", "juvo-setup-why", "Say or type any of these to start it:"),
    phrases,
    details,
    buttons,
  );
  return card;
}

export function renderSkills(root: HTMLElement, view: SkillsView, actions: SkillsActions): void {
  const section = el("section", "juvo-setup-section");
  section.append(
    el("h2", "juvo-setup-heading", "Skills"),
    el(
      "p",
      "juvo-setup-note",
      "When Juvo finishes a task of several steps, the bar offers “Save as Skill”. Next time, ask the same way and Juvo does it again, without working it out. Every step still asks first where it should.",
    ),
  );
  if (view.notice) {
    const notice = el("p", "juvo-tryout-line", view.notice);
    notice.setAttribute("role", "status");
    section.append(notice);
  }
  if (view.skills.length === 0) {
    section.append(el("p", "juvo-notes-none", "No skills yet."));
  }
  for (const skill of view.skills) section.append(skillCard(skill, actions));

  // A skill from someone else: paste, look at every step, then keep it.
  const bring = el("section", "juvo-setup-section");
  bring.append(el("h2", "juvo-setup-heading", "Add a skill someone gave you"));
  if (view.preview) {
    const preview = view.preview;
    bring.append(
      el("p", "juvo-setup-name", preview.name),
      el("p", "juvo-setup-why", `Starts when you say: ${preview.phrases.join(" · ")}`),
      el("p", "juvo-setup-why", "It would do exactly this:"),
      stepsList(preview.steps),
    );
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(
      button("Keep this skill", actions.keep, "juvo-button-primary"),
      button("Do not keep it", actions.discard),
    );
    bring.append(
      buttons,
      el("p", "juvo-setup-note", "Keeping it does not run it. It runs only when you start it."),
    );
  } else {
    const text = el("textarea", "juvo-field juvo-skill-paste");
    text.rows = 4;
    text.placeholder = "Paste the skill's text here";
    text.value = view.pasted;
    text.setAttribute("aria-label", "The text of a skill someone gave you");
    const buttons = el("div", "juvo-setup-buttons");
    buttons.append(
      button("Show me what it does", () => {
        const pasted = text.value.trim();
        if (pasted) actions.review(pasted);
      }),
    );
    bring.append(text, buttons);
  }
  root.replaceChildren(section, bring);
}
