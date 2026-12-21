// Draws Rekey's icon at every size, then writes the SVGs beside this script, the site's copy,
// crates/rekey/assets/rekey.ico, the tray art in crates/rekey/src/tray/art.rs, and the Store
// package's logos in installer/msix/Assets.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const VIOLET = [0xa8, 0x55, 0xf7];
const ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 256];
const TRAY_SIZES = [16, 20, 24, 32, 40, 48];
// The Store package's logos at scale 100, as [name, width, height, frame, top]: the icon's
// 256-pixel frame drawn at `frame` pixels, centered across and `top` pixels down. Each is
// written at every scale in MSIX_SCALES, and Square44x44Logo also at every target size, plated
// and unplated, for the taskbar and Start.
const MSIX_LOGOS = [
  ["Square44x44Logo", 44, 44, 44, 0],
  ["Square150x150Logo", 150, 150, 100, 25],
  ["Wide310x150Logo", 310, 150, 100, 25],
  ["StoreLogo", 50, 50, 50, 0],
];
const MSIX_SCALES = [100, 125, 150, 200, 400];
const MSIX_TARGET_SIZES = [
  16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256,
];
// Samples per pixel along each axis when measuring coverage.
const SAMPLES = 16;

// The 16 px glyph, placed by hand: "X" is solid, "+" a half-tone pixel that rounds a corner.
// The top-right loop opens at its top-left and ends in a head pointing down at the square.
const LOOP16 = [
  "+XX+....XX+",
  "X..X..XXX.X",
  "X..X...X..X",
  "XXXXXXXXXXX",
  "...X...X...",
  "...X...X...",
  "...X...X...",
  "XXXXXXXXXXX",
  "X..X...X..X",
  "X..X...X..X",
  "+XX+...+XX+",
];
const HALF = 0.45;

function bitmap(rows, x0, y0) {
  return {
    inside(px, py) {
      const ch = rows[Math.floor(py) - y0]?.[Math.floor(px) - x0];
      return ch === "X" || (ch === "+" && px - Math.floor(px) < HALF);
    },
    svg(fill) {
      let full = "";
      let half = "";
      rows.forEach((row, y) =>
        [...row].forEach((ch, x) => {
          const d = `M${x0 + x} ${y0 + y}h1v1h-1z`;
          if (ch === "X") full += d;
          else if (ch === "+") half += d;
        }),
      );
      return `<path d="${full}" fill="${fill}"/><path d="${half}" fill="${fill}" opacity="${HALF}"/>`;
    },
  };
}

// The ⌘ as one stroked line, inner square of half-size a and loops of radius r, with the
// top-right loop cut short by `gap` degrees and finished with an arrowhead of half-width `head`.
function loopCmd(cx, cy, a, r, w, head, gap) {
  const L = cx - a,
    R = cx + a,
    T = cy - a,
    B = cy + a;
  const f = (n) => +n.toFixed(3);
  const t = ((180 + gap) * Math.PI) / 180;
  const [tx, ty] = [R + r, T - r];
  const ex = f(tx + r * Math.cos(t));
  const ey = f(ty + r * Math.sin(t));
  // The arc runs with decreasing angle, so its direction at the end is (sin t, -cos t).
  const dx = Math.sin(t),
    dy = -Math.cos(t);
  const len = head * 1.25;
  const tri = [
    [ex - dy * head, ey + dx * head],
    [ex + dy * head, ey - dx * head],
    [ex + dx * len, ey + dy * len],
  ];
  const segments = [
    [R, T, R, B + r],
    [R + r, B, L - r, B],
    [L, B + r, L, T - r],
    [L - r, T, R + r, T],
  ];
  // Whole loops leave out the quarter facing the middle; the top-right one stops at the head.
  const loops = [
    [R + r, B + r, -1, -1],
    [L - r, B + r, 1, -1],
    [L - r, T - r, 1, 1],
  ];
  const segmentDistance = (px, py, [x1, y1, x2, y2]) => {
    const sx = x2 - x1,
      sy = y2 - y1;
    const u = Math.max(
      0,
      Math.min(1, ((px - x1) * sx + (py - y1) * sy) / (sx * sx + sy * sy)),
    );
    return Math.hypot(px - (x1 + u * sx), py - (y1 + u * sy));
  };
  const inTriangle = (px, py) => {
    const sign = (p, q) =>
      (px - q[0]) * (p[1] - q[1]) - (p[0] - q[0]) * (py - q[1]);
    const s1 = sign(tri[0], tri[1]),
      s2 = sign(tri[1], tri[2]),
      s3 = sign(tri[2], tri[0]);
    return !((s1 < 0 || s2 < 0 || s3 < 0) && (s1 > 0 || s2 > 0 || s3 > 0));
  };
  const d = [
    `M${R} ${T}V${B + r}A${r} ${r} 0 1 0 ${R + r} ${B}`,
    `H${L - r}A${r} ${r} 0 1 0 ${L} ${B + r}`,
    `V${T - r}A${r} ${r} 0 1 0 ${L - r} ${T}`,
    `H${R + r}A${r} ${r} 0 1 0 ${ex} ${ey}`,
  ].join("");
  const headPath = `M${tri.map(([x, y]) => `${f(x)} ${f(y)}`).join("L")}Z`;
  return {
    inside(px, py) {
      if (inTriangle(px, py)) return true;
      for (const segment of segments)
        if (segmentDistance(px, py, segment) <= w / 2) return true;
      for (const [lx, ly, sx, sy] of loops) {
        if ((px - lx) * sx > 0 && (py - ly) * sy > 0) continue;
        if (Math.abs(Math.hypot(px - lx, py - ly) - r) <= w / 2) return true;
      }
      const angle = (Math.atan2(py - ty, px - tx) * 180) / Math.PI;
      return (
        angle >= -180 + gap &&
        angle <= 90 &&
        Math.abs(Math.hypot(px - tx, py - ty) - r) <= w / 2
      );
    },
    svg: (color) =>
      `<path d="${d}" fill="none" stroke="${color}" stroke-width="${w}" stroke-linejoin="round"/><path d="${headPath}" fill="${color}"/>`,
  };
}

// [cx, cy, a, r, stroke, head, gap] for each vector size; 64 and up scale the 256 drawing.
const VECTOR = {
  20: [10, 10.5, 3, 2.5, 1.5, 1.8, 44],
  24: [12, 12.5, 3.5, 3, 1.75, 2.1, 44],
  32: [16, 17, 5, 4, 2.5, 2.9, 44],
  40: [20, 21, 6, 5, 3, 3.6, 44],
  48: [24, 25, 7.5, 6, 3.5, 4.3, 44],
};
function glyph(size) {
  if (size === 16) return bitmap(LOOP16, 2, 3);
  if (VECTOR[size]) return loopCmd(...VECTOR[size]);
  const k = size / 256;
  return loopCmd(128 * k, 132 * k, 26 * k, 24 * k, 22 * k, 20 * k, 44);
}

const measured = new Map();
function measure(size) {
  if (!measured.has(size)) measured.set(size, measureUncached(size));
  return measured.get(size);
}
function measureUncached(size) {
  const shape = glyph(size);
  const out = [];
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let hit = 0;
      for (let sy = 0; sy < SAMPLES; sy++) {
        for (let sx = 0; sx < SAMPLES; sx++) {
          if (shape.inside(x + (sx + 0.5) / SAMPLES, y + (sy + 0.5) / SAMPLES))
            hit++;
        }
      }
      out.push(hit / (SAMPLES * SAMPLES));
    }
  }
  return out;
}

// The app icon as straight-alpha RGBA: the glyph in violet, its `size` frame placed at
// `left`, `top` on a clear `width` by `height` image.
function appPixels(size, width = size, height = size, left = 0, top = 0) {
  const rgba = Buffer.alloc(width * height * 4);
  measure(size).forEach((cover, i) => {
    if (cover === 0) return;
    const x = left + (i % size);
    const y = top + Math.floor(i / size);
    rgba.set([...VIOLET, Math.round(cover * 255)], (y * width + x) * 4);
  });
  return rgba;
}

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let c = 0xffffffff;
  for (const byte of bytes) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length);
  head.write(type, 4, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])));
  return Buffer.concat([head, data, crc]);
}
function png(size, rgba, height = size) {
  const width = size;
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 6, 0, 0, 0], 8);
  const raw = Buffer.alloc(height * (width * 4 + 1));
  for (let y = 0; y < height; y++)
    rgba.copy(raw, y * (width * 4 + 1) + 1, y * width * 4, (y + 1) * width * 4);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
function ico(images) {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(({ size, data }, i) => {
    const entry = 6 + 16 * i;
    header[entry] = size % 256;
    header[entry + 1] = size % 256;
    header.writeUInt16LE(1, entry + 4);
    header.writeUInt16LE(32, entry + 6);
    header.writeUInt32LE(data.length, entry + 8);
    header.writeUInt32LE(offset, entry + 12);
    offset += data.length;
  });
  return Buffer.concat([header, ...images.map((image) => image.data)]);
}

function svg(size, body, viewBox = `0 0 ${size} ${size}`) {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="${viewBox}">${body}</svg>\n`;
}
const hex = `#${VIOLET.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
const appSvg = (size, viewBox) => svg(size, glyph(size).svg(hex), viewBox);
const traySvg = (size) => svg(size, glyph(size).svg("currentColor"));

// One character per pixel: "." is clear, then 1 to f in sixteenths of full coverage.
function trayRows(size) {
  const levels = measure(size).map((cover) => Math.round(cover * 15));
  const rows = [];
  for (let y = 0; y < size; y++) {
    rows.push(
      levels
        .slice(y * size, (y + 1) * size)
        .map((l) => (l === 0 ? "." : l.toString(16)))
        .join(""),
    );
  }
  return rows;
}
function trayArt() {
  const arts = TRAY_SIZES.map(
    (size) =>
      `    Art {\n        size: ${size},\n        rows: &[\n${trayRows(size)
        .map((row) => `            "${row}",\n`)
        .join("")}        ],\n    },\n`,
  ).join("");
  return `//! The tray icon's pixels, generated by \`node assets/icon/build.mjs\`. Each character is one
//! pixel's coverage: \`.\` is clear, then \`1\` to \`f\` in sixteenths of solid.

use super::Art;

pub const ART: [Art; ${TRAY_SIZES.length}] = [\n${arts}];\n`;
}

// Names follow MRT's qualifiers, and installer/build.ps1 indexes them into resources.pri.
function msixLogos() {
  const logos = {};
  for (const [name, width, height, frame, top] of MSIX_LOGOS) {
    for (const scale of MSIX_SCALES) {
      const k = scale / 100;
      const [w, h, f] = [width, height, frame].map((n) => Math.round(n * k));
      const pixels = appPixels(
        f,
        w,
        h,
        Math.floor((w - f) / 2),
        Math.round(top * k),
      );
      logos[`${name}.scale-${scale}.png`] = png(w, pixels, h);
    }
  }
  for (const size of MSIX_TARGET_SIZES) {
    const data = png(size, appPixels(size));
    for (const form of ["", "_altform-unplated", "_altform-lightunplated"])
      logos[`Square44x44Logo.targetsize-${size}${form}.png`] = data;
  }
  return logos;
}

mkdirSync(join(root, "crates", "rekey", "src", "tray"), { recursive: true });
for (const size of ICO_SIZES)
  writeFileSync(join(here, `app-${size}.svg`), appSvg(size));
for (const size of TRAY_SIZES)
  writeFileSync(join(here, `tray-${size}.svg`), traySvg(size));
// The web copy, for the settings header, the site, and its favicon, is cropped to the glyph.
const web = appSvg(256, "40 44 176 176");
writeFileSync(join(here, "icon.svg"), web);
writeFileSync(join(root, "site", "public", "assets", "icon.svg"), web);
writeFileSync(
  join(root, "crates", "rekey", "assets", "rekey.ico"),
  ico(ICO_SIZES.map((size) => ({ size, data: png(size, appPixels(size)) }))),
);
writeFileSync(
  join(root, "crates", "rekey", "src", "tray", "art.rs"),
  trayArt(),
);
const msixAssets = join(root, "installer", "msix", "Assets");
mkdirSync(msixAssets, { recursive: true });
for (const [file, data] of Object.entries(msixLogos()))
  writeFileSync(join(msixAssets, file), data);
