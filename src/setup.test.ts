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
      { permission: "Microphone", status: "Granted" },
      { permission: "Accessibility", status: "NotDetermined" },
      { permission: "ScreenRecording", status: "Denied" },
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
        { permission: "Microphone", status: "Granted" },
        { permission: "ScreenRecording", status: "NotRequired" },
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

  it("asks once, and sends a refused permission to the system settings", () => {
    const { actions, press, labels } = draw(firstSetup(status()));
    press("Allow Accessibility");
    expect(actions.allow).toHaveBeenCalledWith("Accessibility");
    expect(labels()).not.toContain("Allow Screen Recording");
    expect(labels()).not.toContain("Open settings for Microphone");
    press("Open settings for Screen Recording");
    expect(actions.openSettings).toHaveBeenCalledWith("ScreenRecording");
    press("Check again");
    expect(actions.refresh).toHaveBeenCalledOnce();
  });
});
