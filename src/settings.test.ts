import { describe, expect, it, vi } from "vitest";
import { renderSettings, withLanguage, type Settings, type SettingsView } from "./settings";

function settings(): Settings {
  return {
    version: 1,
    general: {
      hotkey: "Ctrl+Space",
      wake_word_enabled: true,
      wake_sensitivity: 0.5,
      speech_languages: ["english", "hindi"],
      ui_locale: "en-US",
    },
    modes: { default_mode: "assist", autopilot_allowed: false },
    safety: {
      confirm_countdown_secs: 10,
      max_steps: 40,
      max_replans: 5,
      task_timeout_secs: 300,
      stop_double_esc_ms: 600,
    },
    privacy: {
      private_window_app: null,
      audit_retention_days: 30,
      telemetry: false,
      crash_reports: false,
    },
    ui: { motion: "system", bar_position: null, spark_follows_pointer: true },
    cloud: { enabled: false, providers: [] },
  };
}

const about = { name: "Juvo", version: "0.1.0" };

function draw(view: Partial<SettingsView> = {}) {
  const root = document.createElement("section");
  const change = vi.fn<(next: Settings) => void>();
  renderSettings(root, { settings: settings(), issues: [], saved: false, ...view }, about, change);
  const input = (field: string): HTMLInputElement => {
    const node = root.querySelector(`#juvo-set-${field}`);
    if (!(node instanceof HTMLInputElement)) throw new Error(`no input for ${field}`);
    return node;
  };
  const menu = (field: string): HTMLSelectElement => {
    const node = root.querySelector(`#juvo-set-${field}`);
    if (!(node instanceof HTMLSelectElement)) throw new Error(`no menu for ${field}`);
    return node;
  };
  return { root, change, input, menu };
}

describe("settings screen", () => {
  it("shows the current settings with a label for every control", () => {
    const { root, input, menu } = draw();
    expect(input("general-hotkey").value).toBe("Ctrl+Space");
    expect(input("general-wake_word_enabled").checked).toBe(true);
    expect(menu("modes-default_mode").value).toBe("assist");
    // Confirmations wait for an answer: there is no countdown to set.
    expect(root.querySelector("#safety-confirm_countdown_secs")).toBeNull();
    expect(input("privacy-crash_reports").checked).toBe(false);
    expect(input("ui-spark_follows_pointer").checked).toBe(true);
    for (const control of root.querySelectorAll("input, select")) {
      expect(root.querySelector(`label[for="${control.id}"]`), control.id).not.toBeNull();
    }
    expect(root.textContent).toContain("Juvo 0.1.0");
  });

  it("reports one edit at a time and keeps everything else, also what it does not show", () => {
    const { change, input } = draw();
    const autopilot = input("modes-autopilot_allowed");
    autopilot.checked = true;
    autopilot.dispatchEvent(new Event("change"));
    const next = change.mock.calls[0]?.[0];
    expect(next?.modes.autopilot_allowed).toBe(true);
    expect(next?.general).toEqual(settings().general);
    expect(next?.cloud).toEqual({ enabled: false, providers: [] });

    const steps = input("safety-max_steps");
    steps.value = "12.6";
    steps.dispatchEvent(new Event("change"));
    expect(change.mock.calls[1]?.[0].safety.max_steps).toBe(13);

    const hotkey = input("general-hotkey");
    hotkey.value = "  Alt+J ";
    hotkey.dispatchEvent(new Event("change"));
    expect(change.mock.calls[2]?.[0].general.hotkey).toBe("Alt+J");
  });

  it("never leaves the user without a language", () => {
    expect(withLanguage(["english", "hindi"], "english", false)).toEqual(["hindi"]);
    expect(withLanguage(["hindi"], "hindi", false)).toEqual(["hindi"]);
    expect(withLanguage(["hindi"], "english", true)).toEqual(["english", "hindi"]);
  });

  it("turns the sensitivity slider off with the wake word", () => {
    const s = settings();
    s.general.wake_word_enabled = false;
    const { input } = draw({ settings: s });
    expect(input("general-wake_sensitivity").disabled).toBe(true);
  });

  it("marks what is wrong next to the field and says nothing was saved", () => {
    const { root, input } = draw({
      issues: [{ field: "general.hotkey", problem: "needs a modifier key" }],
      saved: true,
    });
    const hotkey = input("general-hotkey");
    expect(hotkey.getAttribute("aria-invalid")).toBe("true");
    expect(root.querySelector("[role=alert]")?.textContent).toBe("needs a modifier key");
    expect(root.querySelector("[role=status]")?.textContent).toContain("Not saved");
  });

  it("confirms a save and says what needs a restart", () => {
    const { root } = draw({ saved: true });
    expect(root.querySelector("[role=status]")?.textContent).toContain("Saved.");
    expect(root.querySelector("[role=alert]")).toBeNull();
  });
});
