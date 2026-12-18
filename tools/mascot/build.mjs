// Builds the Juvo mascot face: a 3D model (GLB) and turnaround pictures.
//
//   node tools/mascot/build.mjs
//
// Writes to assets/mascot/. Needs nothing but Node: the shapes are made
// here, and a small built-in renderer draws the pictures from the very
// same triangles that go into the GLB.
//
// The design follows the app icon (a light dot inside a violet-to-teal
// ring): a round Soft White head with indigo eyes and a smile, inside
// the ring, which leans back so it reads as a halo in 3D.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const OUT = join(dirname(fileURLToPath(import.meta.url)), "../../assets/mascot");

// Brand palette (docs/SPEC.md §8.1), sRGB.
const INDIGO = [0x1e, 0x1b, 0x4b];
const VIOLET = [0x7c, 0x3a, 0xed];
const TEAL = [0x2d, 0xd4, 0xbf];
const WHITE = [0xf8, 0xfa, 0xfc];
const BLUSH = [0xc4, 0xb5, 0xfd];

const toLinear = (c) => {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const toSrgb = (v) => {
  const c = Math.min(1, Math.max(0, v));
  return Math.round(255 * (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055));
};
const linear = (rgb) => rgb.map(toLinear);

// ---- small vector helpers ---------------------------------------------------

const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const norm = (a) => {
  const l = Math.hypot(a[0], a[1], a[2]) || 1;
  return [a[0] / l, a[1] / l, a[2] / l];
};
const rad = (deg) => (deg * Math.PI) / 180;
const rotX = (p, a) => {
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c];
};
const rotY = (p, a) => {
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c];
};

// ---- shapes -------------------------------------------------------------------
// A part is { name, color (sRGB), positions, normals, colors?, indices }.
// +Y is up and +Z points at the viewer, as in glTF.

/** A ball stretched by `radii`, turned by `turn(p)` and moved to `center`. */
function ellipsoid(name, color, radii, center, turn = (p) => p, segments = 48) {
  const [positions, normals, indices] = [[], [], []];
  const rings = segments / 2;
  for (let i = 0; i <= rings; i++) {
    const phi = (Math.PI * i) / rings;
    for (let j = 0; j <= segments; j++) {
      const theta = (2 * Math.PI * j) / segments;
      const unit = [
        Math.sin(phi) * Math.cos(theta),
        Math.cos(phi),
        Math.sin(phi) * Math.sin(theta),
      ];
      const p = [unit[0] * radii[0], unit[1] * radii[1], unit[2] * radii[2]];
      const n = norm([unit[0] / radii[0], unit[1] / radii[1], unit[2] / radii[2]]);
      positions.push(add(turn(p), center));
      normals.push(norm(turn(n)));
    }
  }
  const row = segments + 1;
  for (let i = 0; i < rings; i++) {
    for (let j = 0; j < segments; j++) {
      const a = i * row + j;
      indices.push(a, a + 1, a + row, a + 1, a + row + 1, a + row);
    }
  }
  return { name, color, positions, normals, indices };
}

/** A ring. `colorAt(angle)` gives each slice its own colour. */
function torus(name, major, tube, turn, colorAt, segments = 96, sides = 24) {
  const [positions, normals, colors, indices] = [[], [], [], []];
  for (let i = 0; i <= segments; i++) {
    const u = (2 * Math.PI * i) / segments;
    const out = [Math.cos(u), Math.sin(u), 0];
    const color = colorAt(u);
    for (let j = 0; j <= sides; j++) {
      const v = (2 * Math.PI * j) / sides;
      const n = add(mul(out, Math.cos(v)), [0, 0, Math.sin(v)]);
      positions.push(turn(add(mul(out, major), mul(n, tube))));
      normals.push(norm(turn(n)));
      colors.push(color);
    }
  }
  const row = sides + 1;
  for (let i = 0; i < segments; i++) {
    for (let j = 0; j < sides; j++) {
      const a = i * row + j;
      indices.push(a, a + row, a + 1, a + 1, a + row, a + row + 1);
    }
  }
  return { name, color: WHITE, positions, normals, colors, indices };
}

/** A round tube along `points`, each with the surface normal it rests on. */
function tube(name, color, points, surfaceNormals, radius, sides = 16) {
  const [positions, normals, indices] = [[], [], []];
  const last = points.length - 1;
  points.forEach((p, i) => {
    const tangent = norm(sub(points[Math.min(i + 1, last)], points[Math.max(i - 1, 0)]));
    const side = norm(cross(tangent, surfaceNormals[i]));
    const up = cross(side, tangent);
    for (let j = 0; j <= sides; j++) {
      const v = (2 * Math.PI * j) / sides;
      const n = add(mul(up, Math.cos(v)), mul(side, Math.sin(v)));
      positions.push(add(p, mul(n, radius)));
      normals.push(n);
    }
  });
  const row = sides + 1;
  for (let i = 0; i < last; i++) {
    for (let j = 0; j < sides; j++) {
      const a = i * row + j;
      indices.push(a, a + 1, a + row, a + 1, a + row + 1, a + row);
    }
  }
  const part = { name, color, positions, normals, indices };
  // Round ends.
  for (const end of [points[0], points[last]]) {
    merge(part, ellipsoid("", color, [radius, radius, radius], end, undefined, 16));
  }
  return part;
}

function merge(into, other) {
  const offset = into.positions.length;
  into.positions.push(...other.positions);
  into.normals.push(...other.normals);
  for (const i of other.indices) into.indices.push(i + offset);
}

// ---- the face -----------------------------------------------------------------

const HEAD = [1.0, 0.94, 0.92];
/** The point on the head's front for a given x and y, and its normal. */
function onHead(x, y, lift = 0) {
  const z = HEAD[2] * Math.sqrt(Math.max(0, 1 - (x / HEAD[0]) ** 2 - (y / HEAD[1]) ** 2));
  const n = norm([x / HEAD[0] ** 2, y / HEAD[1] ** 2, z / HEAD[2] ** 2]);
  return [add([x, y, z], mul(n, lift)), n];
}

/** Turns a flat-lying shape so it rests on the head at `n`. */
function restOn(n) {
  const yaw = Math.atan2(n[0], n[2]);
  const pitch = -Math.asin(n[1]);
  return (p) => rotY(rotX(p, pitch), yaw);
}

function buildParts() {
  const parts = [ellipsoid("head", WHITE, HEAD, [0, 0, 0], undefined, 64)];

  for (const [side, sx] of [
    ["left", -1],
    ["right", 1],
  ]) {
    const [eyeAt, eyeN] = onHead(sx * 0.34, 0.1, 0.005);
    parts.push(ellipsoid(`eye_${side}`, INDIGO, [0.135, 0.205, 0.05], eyeAt, restOn(eyeN), 32));
    // A highlight up and to the viewer's right in both eyes.
    const [glintAt, glintN] = onHead(sx * 0.34 + 0.045, 0.185, 0.045);
    parts.push(
      ellipsoid(`eye_${side}_glint`, WHITE, [0.042, 0.05, 0.02], glintAt, restOn(glintN), 16),
    );
    const [cheekAt, cheekN] = onHead(sx * 0.56, -0.2, 0.002);
    parts.push(
      ellipsoid(`cheek_${side}`, BLUSH, [0.12, 0.085, 0.012], cheekAt, restOn(cheekN), 24),
    );
  }

  const [smilePoints, smileNormals] = [[], []];
  for (let i = 0; i <= 28; i++) {
    const a = rad(205 + (130 * i) / 28);
    const [p, n] = onHead(0.25 * Math.cos(a), -0.1 + 0.21 * Math.sin(a), 0.012);
    smilePoints.push(p);
    smileNormals.push(n);
  }
  parts.push(tube("smile", INDIGO, smilePoints, smileNormals, 0.032));

  // The ring from the app icon, leaning back like a halo. Violet at the
  // upper left, teal at the lower right, as in the icon.
  const lean = (p) => rotY(rotX(p, rad(-24)), rad(-8));
  const [v, t] = [linear(VIOLET), linear(TEAL)];
  const blend = (u) => {
    const k = 0.5 - 0.5 * Math.cos(u - rad(135));
    return [0, 1, 2].map((c) => v[c] + (t[c] - v[c]) * k);
  };
  parts.push(torus("halo", 1.36, 0.085, lean, blend));
  return parts;
}

// ---- GLB ------------------------------------------------------------------------

function writeGlb(parts, file) {
  const chunks = [];
  let length = 0;
  const [bufferViews, accessors, meshes, materials, nodes] = [[], [], [], [], []];
  const push = (typed, target) => {
    const bytes = Buffer.from(typed.buffer, typed.byteOffset, typed.byteLength);
    const pad = (4 - (bytes.length % 4)) % 4;
    bufferViews.push({ buffer: 0, byteOffset: length, byteLength: bytes.length, target });
    chunks.push(bytes, Buffer.alloc(pad));
    length += bytes.length + pad;
    return bufferViews.length - 1;
  };
  const accessor = (view, componentType, count, type, extra = {}) => {
    accessors.push({ bufferView: view, componentType, count, type, ...extra });
    return accessors.length - 1;
  };

  for (const part of parts) {
    const count = part.positions.length;
    const min = [0, 1, 2].map((c) => Math.min(...part.positions.map((p) => p[c])));
    const max = [0, 1, 2].map((c) => Math.max(...part.positions.map((p) => p[c])));
    const attributes = {
      POSITION: accessor(
        push(new Float32Array(part.positions.flat()), 34962),
        5126,
        count,
        "VEC3",
        {
          min,
          max,
        },
      ),
      NORMAL: accessor(push(new Float32Array(part.normals.flat()), 34962), 5126, count, "VEC3"),
    };
    if (part.colors) {
      const view = push(new Float32Array(part.colors.flat()), 34962);
      attributes.COLOR_0 = accessor(view, 5126, count, "VEC3");
    }
    const wide = count > 65535;
    const indexData = wide ? new Uint32Array(part.indices) : new Uint16Array(part.indices);
    const indices = accessor(
      push(indexData, 34963),
      wide ? 5125 : 5123,
      part.indices.length,
      "SCALAR",
    );
    materials.push({
      name: part.name,
      pbrMetallicRoughness: {
        baseColorFactor: [...linear(part.color), 1],
        metallicFactor: 0,
        roughnessFactor: part.name === "halo" ? 0.3 : 0.55,
      },
    });
    meshes.push({
      name: part.name,
      primitives: [{ attributes, indices, material: materials.length - 1 }],
    });
    nodes.push({ name: part.name, mesh: meshes.length - 1 });
  }

  const root = { name: "juvo_face", children: nodes.map((_, i) => i) };
  const gltf = {
    asset: { version: "2.0", generator: "Juvo tools/mascot/build.mjs", copyright: "Juvo, MIT" },
    scene: 0,
    scenes: [{ name: "Juvo", nodes: [nodes.length] }],
    nodes: [...nodes, root],
    meshes,
    materials,
    accessors,
    bufferViews,
    buffers: [{ byteLength: length }],
  };
  let json = Buffer.from(JSON.stringify(gltf));
  json = Buffer.concat([json, Buffer.alloc((4 - (json.length % 4)) % 4, 0x20)]);
  const bin = Buffer.concat(chunks);
  const header = Buffer.alloc(12);
  header.writeUInt32LE(0x46546c67, 0); // "glTF"
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(12 + 8 + json.length + 8 + bin.length, 8);
  const chunkHeader = (size, type) => {
    const b = Buffer.alloc(8);
    b.writeUInt32LE(size, 0);
    b.writeUInt32LE(type, 4);
    return b;
  };
  writeFileSync(
    file,
    Buffer.concat([
      header,
      chunkHeader(json.length, 0x4e4f534a),
      json,
      chunkHeader(bin.length, 0x004e4942),
      bin,
    ]),
  );
}

// ---- pictures -------------------------------------------------------------------

const SIZE = 768;
const SS = 2; // each picture is drawn twice as large, then smoothed down
const EXTENT = 1.62; // half the width of the view, in model units
const LIGHT = norm([-0.45, 0.6, 0.66]);
const HALF = norm(add(LIGHT, [0, 0, 1]));

/** Draws the parts as seen after `view(p)`; returns linear RGB floats. */
function render(parts, view) {
  const n = SIZE * SS;
  const image = new Float32Array(n * n * 3);
  const depth = new Float32Array(n * n).fill(-Infinity);
  const background = linear(INDIGO);
  for (let i = 0; i < n * n; i++) image.set(background, i * 3);
  const scale = n / (2 * EXTENT);

  for (const part of parts) {
    const base = linear(part.color);
    const pos = part.positions.map((p) => {
      const q = view(p);
      return [n / 2 + q[0] * scale, n / 2 - q[1] * scale, q[2]];
    });
    const nor = part.normals.map((p) => view(p));
    const col = part.colors ?? null;
    for (let t = 0; t < part.indices.length; t += 3) {
      const [ia, ib, ic] = [part.indices[t], part.indices[t + 1], part.indices[t + 2]];
      const [a, b, c] = [pos[ia], pos[ib], pos[ic]];
      const area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
      if (Math.abs(area) < 1e-9) continue;
      const x0 = Math.max(0, Math.floor(Math.min(a[0], b[0], c[0])));
      const x1 = Math.min(n - 1, Math.ceil(Math.max(a[0], b[0], c[0])));
      const y0 = Math.max(0, Math.floor(Math.min(a[1], b[1], c[1])));
      const y1 = Math.min(n - 1, Math.ceil(Math.max(a[1], b[1], c[1])));
      for (let y = y0; y <= y1; y++) {
        for (let x = x0; x <= x1; x++) {
          const [px, py] = [x + 0.5, y + 0.5];
          const wa = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
          const wb = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
          const wc = 1 - wa - wb;
          if (wa < 0 || wb < 0 || wc < 0) continue;
          const z = wa * a[2] + wb * b[2] + wc * c[2];
          const at = y * n + x;
          if (z <= depth[at]) continue;
          depth[at] = z;
          let normal = norm(
            [0, 1, 2].map((k) => wa * nor[ia][k] + wb * nor[ib][k] + wc * nor[ic][k]),
          );
          if (normal[2] < 0) normal = mul(normal, -1);
          const tint = col
            ? [0, 1, 2].map((k) => wa * col[ia][k] + wb * col[ib][k] + wc * col[ic][k])
            : base;
          const diffuse = 0.42 + 0.58 * Math.max(0, dot(normal, LIGHT));
          const shine = 0.16 * Math.max(0, dot(normal, HALF)) ** 40;
          // A soft darkening towards the edge gives the round, cartoon look.
          const rim = 0.86 + 0.14 * normal[2];
          for (let k = 0; k < 3; k++) image[at * 3 + k] = tint[k] * diffuse * rim + shine;
        }
      }
    }
  }
  // Smooth down to the final size.
  const small = new Float32Array(SIZE * SIZE * 3);
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      for (let k = 0; k < 3; k++) {
        let sum = 0;
        for (let dy = 0; dy < SS; dy++) {
          for (let dx = 0; dx < SS; dx++) sum += image[((y * SS + dy) * n + x * SS + dx) * 3 + k];
        }
        small[(y * SIZE + x) * 3 + k] = sum / (SS * SS);
      }
    }
  }
  return small;
}

function writePng(file, width, height, rgb) {
  const raw = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) {
    const row = y * (width * 3 + 1);
    for (let i = 0; i < width * 3; i++) raw[row + 1 + i] = rgb[y * width * 3 + i];
  }
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 2, 0, 0, 0], 8); // 8-bit RGB
  writeFileSync(
    file,
    Buffer.concat([
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      chunk("IHDR", head),
      chunk("IDAT", deflateSync(raw, { level: 9 })),
      chunk("IEND", Buffer.alloc(0)),
    ]),
  );
}

const toBytes = (floats) => Uint8Array.from(floats, toSrgb);

// A 5×7 dot font with just the letters the labels need.
const FONT = {
  F: "11111 10000 10000 11110 10000 10000 10000",
  R: "11110 10001 10001 11110 10100 10010 10001",
  O: "01110 10001 10001 10001 10001 10001 01110",
  N: "10001 11001 10101 10011 10001 10001 10001",
  T: "11111 00100 00100 00100 00100 00100 00100",
  S: "01111 10000 10000 01110 00001 00001 11110",
  I: "11111 00100 00100 00100 00100 00100 11111",
  D: "11110 10001 10001 10001 10001 10001 11110",
  E: "11111 10000 10000 11110 10000 10000 11111",
  B: "11110 10001 10001 11110 10001 10001 11110",
  A: "01110 10001 10001 11111 10001 10001 10001",
  C: "01111 10000 10000 10000 10000 10000 01111",
  K: "10001 10010 10100 11000 10100 10010 10001",
  P: "11110 10001 10001 11110 10000 10000 10000",
  H: "10001 10001 10001 11111 10001 10001 10001",
  Q: "01110 10001 10001 10001 10101 10010 01101",
  U: "10001 10001 10001 10001 10001 10001 01110",
  " ": "00000 00000 00000 00000 00000 00000 00000",
};

function label(bytes, width, text, left, top, dot) {
  const color = WHITE;
  let x = left - (text.length * 6 * dot - dot) / 2;
  for (const ch of text) {
    FONT[ch].split(" ").forEach((row, r) => {
      [...row].forEach((bit, c) => {
        if (bit !== "1") return;
        for (let dy = 0; dy < dot; dy++) {
          for (let dx = 0; dx < dot; dx++) {
            const at = ((top + r * dot + dy) * width + Math.round(x) + c * dot + dx) * 3;
            bytes.set(color, at);
          }
        }
      });
    });
    x += 6 * dot;
  }
}

const VIEWS = [
  ["front", "FRONT", (p) => p],
  ["three-quarter", "THREE QUARTER", (p) => rotX(rotY(p, rad(-35)), rad(10))],
  ["side", "SIDE", (p) => rotY(p, rad(-90))],
  ["back", "BACK", (p) => rotY(p, rad(180))],
  ["top", "TOP", (p) => rotX(p, rad(90))],
];

function main() {
  mkdirSync(OUT, { recursive: true });
  const parts = buildParts();
  writeGlb(parts, join(OUT, "juvo-face.glb"));

  const band = 72;
  const sheetWidth = SIZE * VIEWS.length;
  const sheet = new Uint8Array(sheetWidth * (SIZE + band) * 3);
  for (let i = 0; i < sheet.length; i += 3) sheet.set(INDIGO, i);
  VIEWS.forEach(([name, title, view], index) => {
    const bytes = toBytes(render(parts, view));
    writePng(join(OUT, `juvo-face-${name}.png`), SIZE, SIZE, bytes);
    for (let y = 0; y < SIZE; y++) {
      const row = bytes.subarray(y * SIZE * 3, (y + 1) * SIZE * 3);
      sheet.set(row, (y * sheetWidth + index * SIZE) * 3);
    }
    label(sheet, sheetWidth, title, index * SIZE + SIZE / 2, SIZE + 22, 4);
  });
  writePng(join(OUT, "juvo-face-turnaround.png"), sheetWidth, SIZE + band, sheet);

  const triangles = parts.reduce((sum, p) => sum + p.indices.length / 3, 0);
  console.log(`${String(parts.length)} parts, ${String(triangles)} triangles → ${OUT}`);
}

main();
