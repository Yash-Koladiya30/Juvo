import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeEach, describe, expect, it } from "vitest";
import { FIXTURE_SECRET, setupFixture } from "./fixture";

const html = readFileSync(resolve(process.cwd(), "fixture.html"), "utf8");

function load(): Document {
  const body = /<body>([\s\S]*)<\/body>/.exec(html)?.[1] ?? "";
  document.body.innerHTML = body.replace(/<script[\s\S]*?<\/script>/g, "");
  setupFixture(document);
  return document;
}

function q(sel: string): HTMLElement {
  const el = document.querySelector<HTMLElement>(sel);
  if (!el) throw new Error(sel);
  return el;
}

function input(sel: string): HTMLInputElement {
  const el = q(sel);
  if (!(el instanceof HTMLInputElement)) throw new Error(sel);
  return el;
}

describe("fixture page", () => {
  beforeEach(() => {
    load();
  });

  it("pre-fills the password with the known secret", () => {
    expect(input("#password").value).toBe(FIXTURE_SECRET);
    expect(input("#password").type).toBe("password");
  });

  it("save shows the entered name", () => {
    input("#name").value = "Priya";
    q("#save").click();
    expect(q("#status").textContent).toBe("Saved Priya");
  });

  it("delete opens a dialog that cancel closes", () => {
    q("#delete").click();
    expect(q("#dialog").hidden).toBe(false);
    q("#cancel").click();
    expect(q("#dialog").hidden).toBe(true);
    expect(q("#status").textContent).toBe("");
  });
});
