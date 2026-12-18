import { describe, expect, it, vi } from "vitest";
import { emptySkills, renderSkills, type SkillRow, type SkillsView } from "./skills";

const report: SkillRow = {
  id: "weekly-report",
  name: "Weekly report",
  phrases: ["do my weekly report"],
  steps: ["Open Numbers", "Click button “Export”"],
};

function draw(view: SkillsView) {
  const root = document.createElement("div");
  const actions = {
    run: vi.fn<(id: string) => void>(),
    rename: vi.fn<(id: string, name: string) => void>(),
    setPhrases: vi.fn<(id: string, phrases: string[]) => void>(),
    remove: vi.fn<(id: string) => void>(),
    exportSkill: vi.fn<(id: string) => void>(),
    review: vi.fn<(text: string) => void>(),
    keep: vi.fn(),
    discard: vi.fn(),
  };
  renderSkills(root, view, actions);
  const press = (label: string): void => {
    const found = [...root.querySelectorAll("button")].find((b) => b.textContent === label);
    if (!found) throw new Error(`no button "${label}"`);
    found.click();
  };
  return { root, actions, press };
}

describe("skills", () => {
  it("says how a skill comes to be when there are none", () => {
    const { root } = draw(emptySkills);
    expect(root.textContent).toContain("No skills yet.");
    expect(root.textContent).toContain("Save as Skill");
  });

  it("shows a skill's phrases and every step, and runs, exports and deletes it", () => {
    const { root, actions, press } = draw({ ...emptySkills, skills: [report] });
    expect([...root.querySelectorAll(".juvo-skill-steps li")].map((l) => l.textContent)).toEqual([
      "Open Numbers",
      "Click button “Export”",
    ]);
    expect(root.querySelector("summary")?.textContent).toBe("2 steps");
    press("Run Weekly report");
    expect(actions.run).toHaveBeenCalledWith("weekly-report");
    press("Export Weekly report");
    expect(actions.exportSkill).toHaveBeenCalledWith("weekly-report");
    press("Delete Weekly report");
    expect(actions.remove).toHaveBeenCalledWith("weekly-report");
  });

  it("renames, but never to nothing", () => {
    const { root, actions } = draw({ ...emptySkills, skills: [report] });
    const name = root.querySelector<HTMLInputElement>(".juvo-skill-name");
    if (!name) throw new Error("no name field");
    name.value = "  ";
    name.dispatchEvent(new Event("change"));
    expect(actions.rename).not.toHaveBeenCalled();
    expect(name.value).toBe("Weekly report");
    name.value = " Friday report ";
    name.dispatchEvent(new Event("change"));
    expect(actions.rename).toHaveBeenCalledWith("weekly-report", "Friday report");
  });

  it("takes phrases one per line, and keeps the old ones rather than none", () => {
    const { root, actions } = draw({ ...emptySkills, skills: [report] });
    const phrases = root.querySelector<HTMLTextAreaElement>(".juvo-skill-phrases");
    if (!phrases) throw new Error("no phrases field");
    phrases.value = "do my weekly report\n\n  weekly numbers  \n";
    phrases.dispatchEvent(new Event("change"));
    expect(actions.setPhrases).toHaveBeenCalledWith("weekly-report", [
      "do my weekly report",
      "weekly numbers",
    ]);
    phrases.value = "\n ";
    phrases.dispatchEvent(new Event("change"));
    expect(actions.setPhrases).toHaveBeenCalledOnce();
    expect(phrases.value).toBe("do my weekly report");
  });

  it("shows a skill from someone else step by step before it can be kept", () => {
    const pasting = draw(emptySkills);
    const text = pasting.root.querySelector<HTMLTextAreaElement>(".juvo-skill-paste");
    pasting.press("Show me what it does");
    expect(pasting.actions.review).not.toHaveBeenCalled();
    if (text) text.value = ' {"name":"x"} ';
    pasting.press("Show me what it does");
    expect(pasting.actions.review).toHaveBeenCalledWith('{"name":"x"}');

    const { root, actions, press } = draw({ ...emptySkills, preview: report });
    expect(root.textContent).toContain("It would do exactly this:");
    expect(root.textContent).toContain("Click button “Export”");
    expect(root.textContent).toContain("Keeping it does not run it.");
    press("Do not keep it");
    expect(actions.discard).toHaveBeenCalledOnce();
    press("Keep this skill");
    expect(actions.keep).toHaveBeenCalledOnce();
  });

  it("tells the user where an export went or what went wrong", () => {
    const { root } = draw({ ...emptySkills, notice: "Saved to ~/Downloads/juvo-skill-x.json" });
    expect(root.querySelector('[role="status"]')?.textContent).toContain("juvo-skill-x.json");
  });
});
