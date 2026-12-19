// Builds the pictures in the README (assets/readme/*.svg).
//
// GitHub shows no web fonts, so every word is drawn as outlines from the
// brand fonts (Great Vibes for the name, Josefin Sans, Jost, IBM Plex Mono). Each picture comes in a
// dark and a light version; the README picks by the reader's theme.
//
//   node tools/readme/build.mjs

import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import opentype from "opentype.js";

const require = createRequire(import.meta.url);
const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const out = join(root, "assets", "readme");

function font(pkg, file) {
  const path = require.resolve(`@fontsource/${pkg}/files/${file}`);
  const data = readFileSync(path);
  return opentype.parse(data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength));
}

const FONTS = {
  // A joined script: never track it, or the letters come apart.
  name: font("great-vibes", "great-vibes-latin-400-normal.woff"),
  heading: font("josefin-sans", "josefin-sans-latin-600-normal.woff"),
  ui: font("jost", "jost-latin-400-normal.woff"),
  strong: font("jost", "jost-latin-600-normal.woff"),
  mono: font("ibm-plex-mono", "ibm-plex-mono-latin-500-normal.woff"),
};

const THEMES = {
  dark: {
    page: "#0B1220",
    raised: "#141E30",
    line: "#334564",
    text: "#FFFFFF",
    soft: "#8FA3BC",
    accent: "#3EB6FF",
    onAccent: "#0B1220",
  },
  light: {
    page: "#EAF4FB",
    raised: "#FFFFFF",
    line: "#C5D9E8",
    text: "#0B1220",
    soft: "#4A5F7A",
    accent: "#0B7FD1",
    onAccent: "#FFFFFF",
  },
};

const num = (n) => Number(n.toFixed(2));

/** Words as outlines. `anchor` is start, middle or end; `track` is in em. */
function text(words, x, y, size, face, fill, { anchor = "start", track = 0 } = {}) {
  const f = FONTS[face];
  for (const ch of words) {
    if (ch !== " " && f.charToGlyph(ch).index === 0) {
      throw new Error(`"${ch}" is not in the ${face} font`);
    }
  }
  const options = { letterSpacing: track };
  const width = f.getAdvanceWidth(words, size, options);
  const left = anchor === "middle" ? x - width / 2 : anchor === "end" ? x - width : x;
  const d = f.getPath(words, left, y, size, options).toPathData(2);
  return `<path fill="${fill}" d="${d}"/>`;
}

function width(words, size, face, track = 0) {
  return FONTS[face].getAdvanceWidth(words, size, { letterSpacing: track });
}

/** The mascot drawing, placed in a square of `size`. */
function mascot(x, y, size) {
  const svg = readFileSync(join(root, "assets", "mascot", "juvo-face.svg"), "utf8");
  const inner = svg
    .slice(svg.indexOf(">") + 1, svg.lastIndexOf("</svg>"))
    .replace(/<title>.*?<\/title>/, "");
  return `<svg x="${x}" y="${y}" width="${size}" height="${size}" viewBox="0 0 400 400">${inner}</svg>`;
}

function frame(w, h, title, t, body) {
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" role="img">` +
    `<title>${title}</title>` +
    `<rect width="${w}" height="${h}" rx="28" fill="${t.page}"/>${body}</svg>\n`
  );
}

function hero(t) {
  const W = 1280;
  const H = 540;
  const cx = 1010;
  const cy = 270;
  // The Focus Halo: rings around the character.
  const rings = [150, 205, 265, 330]
    .map(
      (r, i) =>
        `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${t.accent}" stroke-width="2" opacity="${[0.5, 0.26, 0.13, 0.06][i]}"/>`,
    )
    .join("");
  // The Progress Ribbon along the top edge.
  const ribbon =
    `<clipPath id="card"><rect width="${W}" height="${H}" rx="28"/></clipPath>` +
    `<g clip-path="url(#card)">${rings}` +
    `<rect width="${W}" height="4" fill="${t.line}"/><rect width="${W * 0.62}" height="4" fill="${t.accent}"/></g>`;

  // The Juvo Bar, hearing a request.
  const bx = 84;
  const by = 408;
  const said = "“Turn on dark mode”";
  const saidW = width(said, 19, "mono");
  const where = "On this device";
  const whereW = width(where, 14, "mono", 0.02) + 26;
  const bw = 70 + saidW + 24 + whereW + 18;
  const wave = [10, 22, 34, 18, 28, 12]
    .map(
      (h, i) =>
        `<rect x="${bx + 24 + i * 7}" y="${by + 30 - h / 2}" width="4" height="${h}" rx="2" fill="${t.accent}"/>`,
    )
    .join("");
  const bar =
    `<rect x="${bx}" y="${by}" width="${num(bw)}" height="60" rx="30" fill="${t.raised}" stroke="${t.line}" stroke-width="1.5"/>` +
    wave +
    text(said, bx + 78, by + 37, 19, "mono", t.text) +
    `<rect x="${num(bx + 78 + saidW + 20)}" y="${by + 15}" width="${num(whereW)}" height="30" rx="15" fill="none" stroke="${t.accent}" stroke-width="1.5"/>` +
    text(where, bx + 78 + saidW + 33, by + 35, 14, "mono", t.accent, { track: 0.02 });

  const body =
    ribbon +
    mascot(cx - 190, cy - 200, 380) +
    text("LOCAL-FIRST VOICE + SCREEN ASSISTANT", 86, 112, 15, "mono", t.accent, { track: 0.14 }) +
    text("Juvo", 94, 236, 136, "name", t.text) +
    text("Say it. Juvo does it.", 86, 334, 36, "heading", t.text) +
    text("Runs your Mac or Windows PC by voice. Private by choice.", 86, 372, 20, "ui", t.soft) +
    bar;
  return frame(W, H, "Juvo: say it, Juvo does it", t, body);
}

function flow(t) {
  const W = 1280;
  const H = 250;
  const steps = [
    ["Listen", "voice or typing"],
    ["Understand", "instant or planned"],
    ["Plan", "steps you can read"],
    ["Act", "one halo per step"],
    ["Verify", "looks again"],
    ["Report", "one line back"],
  ];
  const left = 130;
  const gap = (W - left * 2) / (steps.length - 1);
  const y = 96;
  const done = 3; // The ribbon is filled up to "Act".
  let body =
    `<rect x="${left}" y="${y - 1.5}" width="${W - left * 2}" height="3" fill="${t.line}"/>` +
    `<rect x="${left}" y="${y - 1.5}" width="${gap * done}" height="3" fill="${t.accent}"/>`;
  steps.forEach(([name, note], i) => {
    const x = left + gap * i;
    const on = i <= done;
    body +=
      (i === done
        ? `<circle cx="${x}" cy="${y}" r="30" fill="none" stroke="${t.accent}" stroke-width="2" opacity="0.4"/>`
        : "") +
      `<circle cx="${x}" cy="${y}" r="20" fill="${on ? t.accent : t.page}" stroke="${on ? t.accent : t.line}" stroke-width="2"/>` +
      text(String(i + 1), x, y + 6, 17, "mono", on ? t.onAccent : t.soft, { anchor: "middle" }) +
      text(name, x, y + 72, 22, "heading", t.text, { anchor: "middle" }) +
      text(note, x, y + 100, 15, "ui", t.soft, { anchor: "middle" });
  });
  return frame(W, H, "How a request runs: listen, understand, plan, act, verify, report", t, body);
}

function cards(t, title, items, height) {
  const W = 1280;
  const pad = 40;
  const gap = 24;
  const cw = (W - pad * 2 - gap * (items.length - 1)) / items.length;
  let body = "";
  items.forEach((item, i) => {
    const x = pad + i * (cw + gap);
    const y = pad;
    const h = height - pad * 2;
    body +=
      `<rect x="${num(x)}" y="${y}" width="${num(cw)}" height="${h}" rx="20" fill="${t.raised}" stroke="${item.pick ? t.accent : t.line}" stroke-width="${item.pick ? 2 : 1.5}"/>` +
      text(item.tag, x + 30, y + 46, 14, "mono", t.accent, { track: 0.12 }) +
      text(item.name, x + 30, y + 92, items.length > 2 ? 28 : 34, "heading", t.text, {
        track: -0.01,
      });
    item.lines.forEach((line, n) => {
      const ly = y + 132 + n * 30;
      body +=
        `<rect x="${num(x + 30)}" y="${ly - 9}" width="10" height="3" fill="${t.accent}"/>` +
        text(line, x + 52, ly, 17, "ui", t.soft);
    });
  });
  return frame(W, height, title, t, body);
}

const choice = (t) =>
  cards(
    t,
    "Two ways to start: your own account, or fully on this computer",
    [
      {
        tag: "START FAST",
        name: "Use your own account",
        lines: [
          "ChatGPT plan, OpenRouter, or an API key",
          "Ready in about two minutes",
          "Screen content goes to that company",
        ],
      },
      {
        tag: "KEEP IT PRIVATE",
        name: "Run on this computer",
        pick: true,
        lines: ["Free, offline, no account", "One 2.7 GB download", "Nothing leaves this computer"],
      },
    ],
    310,
  );

const modes = (t) =>
  cards(
    t,
    "Four modes: Preview, Assist, Autopilot, Teach",
    [
      { tag: "LOOK", name: "Preview", lines: ["Shows each target", "Changes nothing"] },
      {
        tag: "DEFAULT",
        name: "Assist",
        pick: true,
        lines: ["Acts through the app", "Your pointer stays yours"],
      },
      {
        tag: "OPT-IN",
        name: "Autopilot",
        lines: ["Real mouse and keys", "When nothing else works"],
      },
      { tag: "LEARN", name: "Teach", lines: ["Points and explains", "You do the clicking"] },
    ],
    270,
  );

mkdirSync(out, { recursive: true });
for (const [name, draw] of Object.entries({ hero, flow, choice, modes })) {
  for (const [theme, t] of Object.entries(THEMES)) {
    writeFileSync(join(out, `${name}-${theme}.svg`), draw(t));
  }
}
console.log(`wrote 8 pictures to ${out}`);
