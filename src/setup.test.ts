import { describe, expect, it, vi } from "vitest";
import {
  firstSetup,
  formatBytes,
  nextSetup,
  renderSetup,
  setupNeeded,
  type SetupActions,
  type SetupStatus,
  type SetupView,
} from "./setup";

function status(): SetupStatus {
  return {
    models: [
      { id: "ears", name: "Whisper small", role: "speech_to_text", bytes: 360e6, installed: true },
      { id: "brain", name: "Qwen 4B", role: "planner", bytes: 2.7e9, installed: false },
    ],
    permissions: [
      { permission: "Microphone", status: "Granted", can_ask: false },
      { permission: "Accessibility", status: "NotDetermined", can_ask: true },
      { permission: "ScreenRecording", status: "Denied", can_ask: true },
      { permission: "SpeechRecognition", status: "Denied", can_ask: false },
    ],
    downloading: false,
  };
}

function draw(view: SetupView) {
  const root = document.createElement("section");
  const actions: SetupActions = {
    download: vi.fn(),
    cancel: vi.fn(),
    allow: vi.fn(),
    openSettings: vi.fn(),
    refresh: vi.fn(),
    restart: vi.fn(),
  };
  renderSetup(root, view, actions);
  const press = (label: string): void => {
    const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
    if (!found) throw new Error(`no button "${label}"`);
    found.click();
  };
  const labels = (): string[] => [...root.querySelectorAll("button")].map((b) => b.textContent);
  return { root, actions, press, labels };
}

describe("setup", () => {
  it("formats sizes", () => {
    expect(formatBytes(2.7e9)).toBe("2.7 GB");
    expect(formatBytes(360e6)).toBe("360 MB");
    expect(formatBytes(5200)).toBe("5 KB");
  });

  it("is needed until every model and permission is there", () => {
    expect(setupNeeded(status())).toBe(true);
    const ready: SetupStatus = {
      models: status().models.map((m) => ({ ...m, installed: true })),
      permissions: [
        { permission: "Microphone", status: "Granted", can_ask: false },
        { permission: "ScreenRecording", status: "NotRequired", can_ask: false },
      ],
      downloading: false,
    };
    expect(setupNeeded(ready)).toBe(false);
    expect(draw(firstSetup(ready)).root.textContent).toContain("Everything is ready.");
  });

  it("offers one download for what is missing", () => {
    const { root, actions, press } = draw(firstSetup(status()));
    expect(root.querySelector('[data-done="true"] .juvo-setup-state')?.textContent).toBe(
      "Installed",
    );
    press("Download (2.7 GB)");
    expect(actions.download).toHaveBeenCalledOnce();
  });

  it("shows progress and lets the user pause", () => {
    const view = nextSetup(firstSetup(status()), {
      state: "progress",
      id: "brain",
      downloaded: 1.35e9,
      total: 2.7e9,
    });
    const { root, actions, press, labels } = draw(view);
    expect(root.textContent).toContain("1.4 GB of 2.7 GB");
    const bar = root.querySelector("progress");
    expect(bar?.value).toBe(1.35e9);
    expect(labels()).not.toContain("Download (2.7 GB)");
    press("Pause download");
    expect(actions.cancel).toHaveBeenCalledOnce();
  });

  it("marks a model installed and asks for a restart when the download ends", () => {
    let view = nextSetup(firstSetup(status()), {
      state: "progress",
      id: "brain",
      downloaded: 1,
      total: 2,
    });
    view = nextSetup(view, { state: "installed", id: "brain" });
    expect(draw(view).labels()).not.toContain("Restart Juvo to use them");
    view = nextSetup(view, { state: "finished" });
    expect(view.status.models.every((m) => m.installed)).toBe(true);
    const { actions, press } = draw(view);
    press("Restart Juvo to use them");
    expect(actions.restart).toHaveBeenCalledOnce();
  });

  it("shows why a download stopped and offers it again", () => {
    let view = nextSetup(firstSetup(status()), {
      state: "failed",
      id: "brain",
      problem: "The connection was lost.",
    });
    view = nextSetup(view, { state: "finished" });
    const { root, labels } = draw(view);
    expect(root.querySelector('[role="alert"]')?.textContent).toBe("The connection was lost.");
    expect(labels()).toContain("Download (2.7 GB)");
  });

  it("asks while asking can help, and sends a refusal to the system settings", () => {
    const { actions, press, labels } = draw(firstSetup(status()));
    press("Allow Accessibility");
    expect(actions.allow).toHaveBeenCalledWith("Accessibility");
    // macOS cannot tell "never asked" from "no" here: asking puts Juvo in the list.
    press("Allow Screen Recording");
    expect(actions.allow).toHaveBeenCalledWith("ScreenRecording");
    expect(labels()).not.toContain("Allow Speech Recognition");
    expect(labels()).not.toContain("Open settings for Microphone");
    press("Open settings for Speech Recognition");
    expect(actions.openSettings).toHaveBeenCalledWith("SpeechRecognition");
    press("Check again");
    expect(actions.refresh).toHaveBeenCalledOnce();
    press("Restart Juvo");
    expect(actions.restart).toHaveBeenCalledOnce();
  });
});
