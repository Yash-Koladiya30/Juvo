// Builds the Juvo mascot in 3D: a model (GLB) and turnaround pictures.
//
//   node tools/mascot/build.mjs
//
// Writes to assets/mascot/. Needs nothing but Node: the shapes are made
// here from the same outlines as the 2D drawing (assets/mascot/juvo-face.svg),
// and a small built-in renderer draws the pictures from the very triangles
// that go into the GLB.
//
// The character is a glossy sky-blue sprite with a white face patch, big
// dark eyes, small fin ears and a curl on its head that ends in a glowing dot.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const OUT = join(dirname(fileURLToPath(import.meta.url)), "../../assets/mascot");

// Colours of the glossy style, sRGB.
const NIGHT = [0x0b, 0x12, 0x20];
const SKY_LIGHT = [0x7a, 0xd8, 0xff];
const SKY = [0x1f, 0x9c, 0xf0];
const SKY_DEEP = [0x06, 0x60, 0xc2];
const WHITE = [0xff, 0xff, 0xff];
const PATCH_SHADE = [0xd8, 0xec, 0xfa];
const CHEEK = [0x8f, 0xd6, 0xff];
const TONGUE = [0x5c, 0xc4, 0xff];
const EYE = [0x10, 0x1b, 0x31];
const EYE_GLOW = [0x2a, 0x6f, 0xa8];

const toLinear = (c) => {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
};
const toSrgb = (v) => {
  const c = Math.min(1, Math.max(0, v));
  return Math.round(255 * (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055));
};
const linear = (rgb) => rgb.map(toLinear);
const mix = (a, b, k) => [0, 1, 2].map((c) => a[c] + (b[c] - a[c]) * k);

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
const rotZ = (p, a) => {
  const [c, s] = [Math.cos(a), Math.sin(a)];
  return [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]];
};

// ---- from the 2D drawing to model space ---------------------------------------
// The drawing is 400 units wide with the head centred on (200, 213) and 138
// units across its half-width. In the model +Y is up and +Z faces the viewer.

const UNIT = 138;
const fromDrawing = ([x, y]) => [(x - 200) / UNIT, -(y - 213) / UNIT];

/** Points along an SVG path made of M, C and Z commands. */
function outline(path, perCurve = 24) {
  const numbers = path.match(/-?\d+(\.\d+)?/g).map(Number);
  const points = [];
  let at = [numbers[0], numbers[1]];
  for (let i = 2; i + 5 < numbers.length + 1; i += 6) {
    const [c1, c2, end] = [
      [numbers[i], numbers[i + 1]],
      [numbers[i + 2], numbers[i + 3]],
      [numbers[i + 4], numbers[i + 5]],
    ];
    for (let s = 0; s < perCurve; s++) {
      const t = s / perCurve;
      const u = 1 - t;
      points.push(
        [0, 1].map(
          (k) =>
            u * u * u * at[k] + 3 * u * u * t * c1[k] + 3 * u * t * t * c2[k] + t * t * t * end[k],
        ),
      );
    }
    at = end;
  }
  points.push(at);
  return points.map(fromDrawing);
}

// ---- shapes -------------------------------------------------------------------
// A part is { name, color (sRGB), positions, normals, colors?, indices,
// roughness?, glow? }.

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

/** A round tube along `points`, with rounded ends. */
function tube(name, color, points, radius, sides = 20) {
  const [positions, normals, indices] = [[], [], []];
  const last = points.length - 1;
  points.forEach((p, i) => {
    const tangent = norm(sub(points[Math.min(i + 1, last)], points[Math.max(i - 1, 0)]));
    const side = norm(cross(tangent, [0, 0, 1]));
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
  for (const end of [points[0], points[last]]) {
    merge(part, ellipsoid("", color, [radius, radius, radius], end, undefined, 20));
  }
  return part;
}

function merge(into, other) {
  const offset = into.positions.length;
  into.positions.push(...other.positions);
  into.normals.push(...other.normals);
  for (const i of other.indices) into.indices.push(i + offset);
}

// The head follows the drawing: seen from the front its edge is the logo's
// own outline (fuller at the cheeks, not a circle), and it is a little
// boxier than a ball from the side and the top as well.
const HEAD_OUTLINE = outline(
  "M200 78C285 78 338 128 338 212C338 300 286 348 200 348C114 348 62 300 62 212C62 128 115 78 200 78Z",
  48,
);
const HEAD_DEPTH = 0.9;
/** Below 1 the profile is boxier than a circle. */
const HEAD_SQUARE = 0.86;
const HEAD_TOP = Math.max(...HEAD_OUTLINE.map((p) => p[1]));
const HEAD_BOTTOM = Math.min(...HEAD_OUTLINE.map((p) => p[1]));

/** How far the outline is from the middle in each direction. */
const HEAD_RADII = Array.from({ length: 720 }, (_, i) => {
  const angle = (2 * Math.PI * i) / 720;
  const [dx, dy] = [Math.cos(angle), Math.sin(angle)];
  let far = 0;
  HEAD_OUTLINE.forEach((p, k) => {
    const q = HEAD_OUTLINE[(k + 1) % HEAD_OUTLINE.length];
    const [ex, ey] = [q[0] - p[0], q[1] - p[1]];
    const det = ex * dy - ey * dx;
    if (Math.abs(det) < 1e-12) return;
    const t = (ex * p[1] - ey * p[0]) / det;
    const u = (dx * p[1] - dy * p[0]) / det;
    if (t > far && u >= 0 && u <= 1) far = t;
  });
  return far;
});

function headRadius(angle) {
  const turn = (((angle / (2 * Math.PI)) % 1) + 1) % 1;
  const at = turn * 720;
  const [i, k] = [Math.floor(at) % 720, at - Math.floor(at)];
  return HEAD_RADII[i] * (1 - k) + HEAD_RADII[(i + 1) % 720] * k;
}

/** Where a direction on a ball lands on the head. */
function headPoint([ux, uy, uz]) {
  const flat = Math.hypot(ux, uy);
  const radius = headRadius(Math.atan2(uy, ux));
  return [
    ux * radius,
    uy * radius,
    Math.sign(uz) * HEAD_DEPTH * Math.abs(uz) ** HEAD_SQUARE * (flat <= 1 ? 1 : 0),
  ];
}

/** The head's own mesh, with normals measured from the surface itself. */
function headShape(name, color, segments = 96) {
  const [positions, normals, indices] = [[], [], []];
  const rings = segments / 2;
  const at = (phi, theta) =>
    headPoint([Math.sin(phi) * Math.cos(theta), Math.sin(phi) * Math.sin(theta), Math.cos(phi)]);
  const tiny = 1e-3;
  for (let i = 0; i <= rings; i++) {
    // The poles face the viewer and the back, where the face is smooth.
    const phi = Math.min(Math.PI - tiny, Math.max(tiny, (Math.PI * i) / rings));
    for (let j = 0; j <= segments; j++) {
      const theta = (2 * Math.PI * j) / segments;
      const p = at(phi, theta);
      const n = norm(
        cross(
          sub(at(phi + tiny, theta), at(phi - tiny, theta)),
          sub(at(phi, theta + tiny), at(phi, theta - tiny)),
        ),
      );
      positions.push(p);
      normals.push(dot(n, p) < 0 ? mul(n, -1) : n);
    }
  }
  const row = segments + 1;
  for (let i = 0; i < rings; i++) {
    for (let j = 0; j < segments; j++) {
      const a = i * row + j;
      indices.push(a, a + row, a + 1, a + 1, a + row, a + row + 1);
    }
  }
  return { name, color, positions, normals, indices };
}

/** The point on the head's front for a given x and y, and its normal. */
function onHead(x, y, lift = 0) {
  const depth = (px, py) => {
    const share = Math.min(1, Math.hypot(px, py) / headRadius(Math.atan2(py, px)));
    return HEAD_DEPTH * Math.sqrt(1 - share * share) ** HEAD_SQUARE;
  };
  const z = depth(x, y);
  const step = 1e-3;
  const n = norm([
    -(depth(x + step, y) - depth(x - step, y)) / (2 * step),
    -(depth(x, y + step) - depth(x, y - step)) / (2 * step),
    1,
  ]);
  return [add([x, y, z], mul(n, lift)), n];
}

/** Turns a flat-lying shape so it rests on the head at `n`. */
function restOn(n) {
  const yaw = Math.atan2(n[0], n[2]);
  const pitch = -Math.asin(n[1]);
  return (p) => rotY(rotX(p, pitch), yaw);
}

/**
 * A thin skin on the head's front in the shape of a 2D outline, such as the
 * face patch with its peak or the open mouth. It is built in rings from the
 * outline towards its middle, so the edge is as smooth as the outline.
 */
function skin(name, color, polygon, lift, rings = 28) {
  // Counter-clockwise seen from the front, so the surface faces the viewer.
  let area = 0;
  polygon.forEach((p, i) => {
    const q = polygon[(i + 1) % polygon.length];
    area += p[0] * q[1] - q[0] * p[1];
  });
  const edge = area < 0 ? [...polygon].reverse() : polygon;
  const middle = [0, 1].map((k) => edge.reduce((sum, p) => sum + p[k], 0) / edge.length);
  const [positions, normals, indices] = [[], [], []];
  const put = (x, y) => {
    const [p, n] = onHead(x, y, lift);
    positions.push(p);
    normals.push(n);
  };
  put(middle[0], middle[1]);
  for (let r = 1; r <= rings; r++) {
    for (const p of edge) {
      put(
        middle[0] + ((p[0] - middle[0]) * r) / rings,
        middle[1] + ((p[1] - middle[1]) * r) / rings,
      );
    }
  }
  const count = edge.length;
  for (let i = 0; i < count; i++) {
    const next = (i + 1) % count;
    indices.push(0, 1 + i, 1 + next);
    for (let r = 1; r < rings; r++) {
      const [a, b] = [1 + (r - 1) * count + i, 1 + (r - 1) * count + next];
      indices.push(a, a + count, b + count, a, b + count, b);
    }
  }
  return { name, color, positions, normals, indices };
}

// ---- the character ------------------------------------------------------------

function buildParts() {
  const head = headShape("head", SKY);
  // Lighter at the top, deeper at the bottom, as in the drawing.
  const [light, mid, deep] = [linear(SKY_LIGHT), linear(SKY), linear(SKY_DEEP)];
  head.colors = head.positions.map((p) => {
    const k = (HEAD_TOP - p[1]) / (HEAD_TOP - HEAD_BOTTOM);
    return k < 0.5 ? mix(light, mid, k * 2) : mix(mid, deep, k * 2 - 1);
  });
  const parts = [head];

  const patch = skin(
    "face_patch",
    WHITE,
    outline(
      "M200 170C226 150 300 160 306 232C311 298 262 328 200 328C138 328 89 298 94 232C100 160 174 150 200 170Z",
    ),
    0.012,
  );
  const [white, shade] = [linear(WHITE), linear(PATCH_SHADE)];
  patch.colors = patch.positions.map((p) =>
    mix(white, shade, Math.min(1, Math.max(0, 0.35 - p[1] * 0.9))),
  );
  patch.roughness = 0.35;
  parts.push(patch);

  for (const [side, sx] of [
    ["left", -1],
    ["right", 1],
  ]) {
    const ear = ellipsoid(`ear_${side}`, SKY, [0.15, 0.225, 0.12], [sx * 1.03, -0.02, 0], (p) =>
      rotZ(p, rad(sx * -12)),
    );
    parts.push(ear);

    const [ex, ey] = fromDrawing([200 + sx * 44, 226]);
    const [eyeAt, eyeN] = onHead(ex, ey, 0.02);
    const eye = ellipsoid(`eye_${side}`, EYE, [0.174, 0.225, 0.05], eyeAt, restOn(eyeN), 40);
    eye.roughness = 0.08;
    parts.push(eye);
    // The sky-blue reflection in the lower half of each eye.
    const [glowAt, glowN] = onHead(ex, ey - 0.105, 0.062);
    parts.push(
      ellipsoid(
        `eye_${side}_reflection`,
        EYE_GLOW,
        [0.105, 0.07, 0.012],
        glowAt,
        restOn(glowN),
        24,
      ),
    );
    // Highlights sit up and to the viewer's left in both eyes.
    const [bigAt, bigN] = onHead(ex - 0.058, ey + 0.087, 0.07);
    const big = ellipsoid(`eye_${side}_glint`, WHITE, [0.06, 0.06, 0.02], bigAt, restOn(bigN), 20);
    const [smallAt, smallN] = onHead(ex + 0.065, ey - 0.036, 0.07);
    merge(big, ellipsoid("", WHITE, [0.026, 0.026, 0.012], smallAt, restOn(smallN), 12));
    big.glow = true;
    parts.push(big);

    const [cx, cy] = fromDrawing([200 + sx * 84, 268]);
    const [cheekAt, cheekN] = onHead(cx, cy, 0.016);
    parts.push(ellipsoid(`cheek_${side}`, CHEEK, [0.15, 0.095, 0.01], cheekAt, restOn(cheekN), 28));
  }

  const mouth = skin("mouth", NIGHT, outline("M176 272C184 296 216 296 224 272Z"), 0.02, 10);
  parts.push(mouth);
  const [tx, ty] = fromDrawing([200, 287]);
  const [tongueAt, tongueN] = onHead(tx, ty, 0.026);
  parts.push(ellipsoid("tongue", TONGUE, [0.085, 0.036, 0.012], tongueAt, restOn(tongueN), 20));

  // The curl stands on the crown; in 3D it leans a little towards the viewer.
  const curlPoints = outline("M194 92C186 54 212 28 240 40C258 48 258 70 242 74", 16).map(
    ([x, y], i, all) => [x, y, 0.12 * (i / (all.length - 1))],
  );
  parts.push(tube("curl", SKY_LIGHT, curlPoints, 12 / UNIT));

  // The dot that lights up when Juvo listens.
  const [ox, oy] = fromDrawing([288, 58]);
  const orb = ellipsoid("orb", WHITE, [0.09, 0.09, 0.09], [ox, oy, 0.12], undefined, 32);
  orb.glow = true;
  parts.push(orb);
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
    const material = {
      name: part.name,
      pbrMetallicRoughness: {
        // Vertex colours carry the gradient where a part has them.
        baseColorFactor: part.colors ? [1, 1, 1, 1] : [...linear(part.color), 1],
        metallicFactor: 0,
        roughnessFactor: part.roughness ?? 0.18,
      },
      // The candy shine: a clear glossy coat over the colour.
      extensions: {
        KHR_materials_clearcoat: { clearcoatFactor: 1, clearcoatRoughnessFactor: 0.06 },
      },
    };
    if (part.glow) material.emissiveFactor = linear(part.color);
    materials.push(material);
    meshes.push({
      name: part.name,
      primitives: [{ attributes, indices, material: materials.length - 1 }],
    });
    nodes.push({ name: part.name, mesh: meshes.length - 1 });
  }

  const root = { name: "juvo", children: nodes.map((_, i) => i) };
  const gltf = {
    asset: { version: "2.0", generator: "Juvo tools/mascot/build.mjs", copyright: "Juvo, MIT" },
    extensionsUsed: ["KHR_materials_clearcoat"],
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
const BACKDROP = [0x14, 0x1e, 0x30];

/** Draws the parts as seen after `view(p)`; returns linear RGB floats. */
function render(parts, view) {
  const n = SIZE * SS;
  const image = new Float32Array(n * n * 3);
  const depth = new Float32Array(n * n).fill(-Infinity);
  const background = linear(BACKDROP);
  for (let i = 0; i < n * n; i++) image.set(background, i * 3);
  const scale = n / (2 * EXTENT);
  const lift = 0.14; // the curl makes the figure taller than it is wide

  for (const part of parts) {
    const base = linear(part.color);
    const pos = part.positions.map((p) => {
      const q = view(p);
      return [n / 2 + q[0] * scale, n / 2 - (q[1] - lift) * scale, q[2]];
    });
    const nor = part.normals.map((p) => view(p));
    const col = part.colors ?? null;
    const gloss = 1 - (part.roughness ?? 0.18);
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
          const tint = col
            ? [0, 1, 2].map((k) => wa * col[ia][k] + wb * col[ib][k] + wc * col[ic][k])
            : base;
          if (part.glow) {
            image.set(tint, at * 3);
            continue;
          }
          let normal = norm(
            [0, 1, 2].map((k) => wa * nor[ia][k] + wb * nor[ib][k] + wc * nor[ic][k]),
          );
          if (normal[2] < 0) normal = mul(normal, -1);
          const diffuse = 0.45 + 0.55 * Math.max(0, dot(normal, LIGHT));
          // A tight, bright highlight is what makes it read as glossy.
          const shine = 0.75 * gloss * Math.max(0, dot(normal, HALF)) ** 90;
          const sheen = 0.1 * gloss * Math.max(0, dot(normal, HALF)) ** 8;
          const rim = 0.84 + 0.16 * normal[2];
          for (let k = 0; k < 3; k++) image[at * 3 + k] = tint[k] * diffuse * rim + shine + sheen;
        }
      }
    }
  }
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

function label(bytes, width, text, left, top, dotSize) {
  let x = left - (text.length * 6 * dotSize - dotSize) / 2;
  for (const ch of text) {
    FONT[ch].split(" ").forEach((row, r) => {
      [...row].forEach((bit, c) => {
        if (bit !== "1") return;
        for (let dy = 0; dy < dotSize; dy++) {
          for (let dx = 0; dx < dotSize; dx++) {
            const at = ((top + r * dotSize + dy) * width + Math.round(x) + c * dotSize + dx) * 3;
            bytes.set(WHITE, at);
          }
        }
      });
    });
    x += 6 * dotSize;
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
  for (let i = 0; i < sheet.length; i += 3) sheet.set(BACKDROP, i);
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
