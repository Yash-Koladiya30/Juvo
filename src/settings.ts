/**
 * The Settings screen. It edits a copy of the settings and hands every
 * change to the app, which checks it and saves it; what is wrong comes
 * back as issues shown next to the field.
 */
import { MODES, type Mode } from "./bar";

/** The parts of `Settings` in `juvo-core` this screen edits. Other parts
 * (models, cloud, voice) are carried along untouched. */
export interface Settings {
  general: {
    hotkey: string;
    wake_word_enabled: boolean;
    wake_sensitivity: number;
    speech_languages: ("english" | "hindi")[];
    ui_locale: string;
  };
  modes: { default_mode: Mode; autopilot_allowed: boolean };
  safety: {
    confirm_countdown_secs: number;
    max_steps: number;
    max_replans: number;
    task_timeout_secs: number;
    stop_double_esc_ms: number;
  };
  privacy: {
    private_window_app: string | null;
    audit_retention_days: number;
    telemetry: boolean;
    crash_reports: boolean;
  };
  ui: {
    motion: "system" | "reduce" | "full";
    bar_position: [number, number] | null;
    spark_follows_pointer: boolean;
  };
  [other: string]: unknown;
}

/** Mirrors `Issue` in `juvo-core`: `field` is a dotted path, or empty. */
export interface Issue {
  field: string;
  problem: string;
}

export interface SettingsView {
  settings: Settings;
  issues: Issue[];
  /** The last change was saved. */
  saved: boolean;
}

export interface AboutInfo {
  name: string;
  version: string;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className !== "") node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** One labelled row: the control, a hint, and anything wrong with it. */
function row(
  field: string,
  label: string,
  control: HTMLElement,
  hint: string | null,
  issues: Issue[],
): HTMLElement {
  const id = `juvo-set-${field.replaceAll(".", "-")}`;
  control.id = id;
  const wrap = el("div", "juvo-set-row");
  const text = el("label", "juvo-set-label", label);
  text.htmlFor = id;
  wrap.append(text, control);
  if (hint) {
    const note = el("p", "juvo-set-hint", hint);
    note.id = `${id}-hint`;
    control.setAttribute("aria-describedby", note.id);
    wrap.append(note);
  }
  for (const issue of issues.filter((i) => i.field === field)) {
    const bad = el("p", "juvo-set-issue", issue.problem);
    bad.setAttribute("role", "alert");
    control.setAttribute("aria-invalid", "true");
    wrap.append(bad);
  }
  return wrap;
}

function checkbox(checked: boolean, onChange: (value: boolean) => void): HTMLInputElement {
  const node = el("input", "juvo-check");
  node.type = "checkbox";
  node.checked = checked;
  node.addEventListener("change", () => {
    onChange(node.checked);
  });
  return node;
}

function number(
  value: number,
  min: number,
  max: number,
  onChange: (value: number) => void,
): HTMLInputElement {
  const node = el("input", "juvo-field juvo-number");
  node.type = "number";
  node.min = String(min);
  node.max = String(max);
  node.value = String(value);
  node.addEventListener("change", () => {
    const next = Number(node.value);
    if (Number.isFinite(next)) onChange(Math.round(next));
  });
  return node;
}

function choice<T extends string>(
  value: T,
  options: readonly (readonly [T, string])[],
  onChange: (value: T) => void,
): HTMLSelectElement {
  const node = el("select", "juvo-field");
  for (const [v, label] of options) {
    const option = el("option", "", label);
    option.value = v;
    node.append(option);
  }
  node.value = value;
  node.addEventListener("change", () => {
    const picked = options.find(([v]) => v === node.value);
    if (picked) onChange(picked[0]);
  });
  return node;
}

function section(title: string, rows: HTMLElement[]): HTMLElement {
  const box = el("fieldset", "juvo-set-section");
  box.append(el("legend", "", title), ...rows);
  return box;
}

/** Adds or removes a spoken language, never leaving the list empty. */
export function withLanguage(
  languages: Settings["general"]["speech_languages"],
  language: "english" | "hindi",
  on: boolean,
): Settings["general"]["speech_languages"] {
  const next = languages.filter((l) => l !== language);
  if (on) next.push(language);
  // Keep a stable order, and at least one language.
  const ordered = (["english", "hindi"] as const).filter((l) => next.includes(l));
  return ordered.length > 0 ? ordered : languages;
}

/** Draws the screen. `change` receives the whole settings with one edit made. */
export function renderSettings(
  root: HTMLElement,
  view: SettingsView,
  about: AboutInfo,
  change: (next: Settings) => void,
): void {
  const { settings: s, issues } = view;
  root.classList.add("juvo-settings");

  const hotkey = el("input", "juvo-field");
  hotkey.type = "text";
  hotkey.value = s.general.hotkey;
  hotkey.autocomplete = "off";
  hotkey.spellcheck = false;
  hotkey.addEventListener("change", () => {
    change({ ...s, general: { ...s.general, hotkey: hotkey.value.trim() } });
  });

  const sensitivity = el("input", "juvo-range");
  sensitivity.type = "range";
  sensitivity.min = "0";
  sensitivity.max = "1";
  sensitivity.step = "0.05";
  sensitivity.value = String(s.general.wake_sensitivity);
  sensitivity.disabled = !s.general.wake_word_enabled;
  sensitivity.addEventListener("change", () => {
    change({ ...s, general: { ...s.general, wake_sensitivity: Number(sensitivity.value) } });
  });

  const language = (which: "english" | "hindi") =>
    checkbox(s.general.speech_languages.includes(which), (on) => {
      const next = withLanguage(s.general.speech_languages, which, on);
      change({ ...s, general: { ...s.general, speech_languages: next } });
    });

  const general = section("General", [
    row(
      "general.hotkey",
      "Talk key",
      hotkey,
      "Hold to talk, tap to type. For example Ctrl+Space.",
      issues,
    ),
    row(
      "general.wake_word_enabled",
      "Listen for “Hey Juvo”",
      checkbox(s.general.wake_word_enabled, (on) => {
        change({ ...s, general: { ...s.general, wake_word_enabled: on } });
      }),
      "The microphone stays on while this is on. Nothing is kept or sent until Juvo hears its name.",
      issues,
    ),
    row(
      "general.wake_sensitivity",
      "How easily it wakes",
      sensitivity,
      "Left: fewer false wakes. Right: hears you more easily.",
      issues,
    ),
    row("general.speech_languages", "I speak English", language("english"), null, issues),
    row("general.speech_languages.hindi", "I speak Hindi", language("hindi"), null, []),
  ]);

  const modes = section("Modes and safety", [
    row(
      "modes.default_mode",
      "Start in",
      choice(
        s.modes.default_mode,
        MODES.map((m) => [m.mode, `${m.label}: ${m.hint}`] as const),
        (mode) => {
          change({ ...s, modes: { ...s.modes, default_mode: mode } });
        },
      ),
      null,
      issues,
    ),
    row(
      "modes.autopilot_allowed",
      "Allow Autopilot",
      checkbox(s.modes.autopilot_allowed, (on) => {
        change({ ...s, modes: { ...s.modes, autopilot_allowed: on } });
      }),
      "Lets Juvo use the real mouse and keyboard when an app offers no other way. It still asks before anything sensitive.",
      issues,
    ),
    row(
      "safety.max_steps",
      "Most steps in one task",
      number(s.safety.max_steps, 1, 200, (value) => {
        change({ ...s, safety: { ...s.safety, max_steps: value } });
      }),
      null,
      issues,
    ),
  ]);

  const privacy = section("Privacy", [
    row(
      "privacy.audit_retention_days",
      "Keep the activity log for (days)",
      number(s.privacy.audit_retention_days, 1, 365, (value) => {
        change({ ...s, privacy: { ...s.privacy, audit_retention_days: value } });
      }),
      "The log never holds what was on your screen, what was typed, or sound.",
      issues,
    ),
    row(
      "privacy.crash_reports",
      "Send crash reports",
      checkbox(s.privacy.crash_reports, (on) => {
        change({ ...s, privacy: { ...s.privacy, crash_reports: on } });
      }),
      "Off unless you turn it on. Reports hold no screen content, text or sound.",
      issues,
    ),
  ]);

  const display = section("Display", [
    row(
      "ui.motion",
      "Motion",
      choice(
        s.ui.motion,
        [
          ["system", "Follow my system setting"],
          ["reduce", "Less motion"],
          ["full", "Full motion"],
        ] as const,
        (motion) => {
          change({ ...s, ui: { ...s.ui, motion } });
        },
      ),
      null,
      issues,
    ),
    row(
      "ui.spark_follows_pointer",
      "Juvo's Spark rides beside my pointer",
      checkbox(s.ui.spark_follows_pointer, (on) => {
        change({ ...s, ui: { ...s.ui, spark_follows_pointer: on } });
      }),
      "The small sky-blue dot stays next to your mouse and flies to whatever Juvo is about to use. Where your pointer is, is never kept.",
      issues,
    ),
  ]);

  const aboutBox = section("About", [
    el("p", "juvo-set-about", `${about.name} ${about.version}`),
    el(
      "p",
      "juvo-set-hint",
      "Free and open source under the MIT licence. Juvo runs on this device.",
    ),
  ]);

  const status = el("p", "juvo-set-status");
  status.setAttribute("role", "status");
  const loose = issues.filter((i) => i.field === "");
  status.textContent =
    issues.length > 0
      ? `Not saved. ${loose.map((i) => i.problem).join(" ") || "Check the marked settings."}`
      : view.saved
        ? "Saved. Changes to the talk key, wake word, languages and starting mode take effect the next time Juvo starts."
        : "";

  root.replaceChildren(status, general, modes, privacy, display, aboutBox);
}
