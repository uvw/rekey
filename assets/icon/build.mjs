// Draws Rekey's icon at every size from one set of shapes, then writes the SVGs beside this
// script, the site's copy, crates/rekey/assets/rekey.ico, and the tray art in
// crates/rekey/src/tray/art.rs.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const BLUE = [0x34, 0x78, 0xf6];
const WHITE = [0xff, 0xff, 0xff];
const ICO_SIZES = [16, 20, 24, 32, 40, 48, 64, 256];
const TRAY_SIZES = [16, 20, 24, 32, 40, 48];
// Samples per pixel along each axis when measuring coverage.
const SAMPLES = 16;

const roundRect = (x, y, w, h, r) => ({
  inside(px, py) {
    if (px < x || py < y || px >= x + w || py >= y + h) return false;
    const dx = Math.max(x + r - px, px - (x + w - r), 0);
    const dy = Math.max(y + r - py, py - (y + h - r), 0);
    return dx * dx + dy * dy <= r * r;
  },
  svg: (fill) =>
    `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${fill}"/>`,
});

const ring = (outer, inner) => ({
  inside: (px, py) => outer.inside(px, py) && !inner.inside(px, py),
  svg: (fill) =>
    `<path d="${outer.path}${inner.path}" fill="${fill}" fill-rule="evenodd"/>`,
});

// A rounded rect as path data, for rings drawn with the even-odd rule.
function roundPath(x, y, w, h, r) {
  const shape = roundRect(x, y, w, h, r);
  shape.path =
    r === 0
      ? `M${x} ${y}h${w}v${h}h${-w}Z`
      : `M${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w} ${y + r}V${y + h - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}H${x + r}A${r} ${r} 0 0 1 ${x} ${y + h - r}V${y + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z`;
  return shape;
}

// The ⌘ on the pixel grid: strokes `t` pixels wide, loop holes `h` wide, `s` between the strokes.
// Straight edges land on whole pixels. `round` is how far the loops go from square (0) to round (1);
// below 20 px round loops blur into blobs.
function gridCmd(x0, y0, t, h, s, round) {
  const p1 = t + h;
  const p2 = 2 * t + h + s;
  const loop = 2 * t + h;
  const ro = (loop / 2) * round;
  const ri = Math.max(0, Math.min(h / 2, ro - t));
  const parts = [];
  for (const lx of [0, p2]) {
    for (const ly of [0, p2]) {
      parts.push(
        ring(
          roundPath(x0 + lx, y0 + ly, loop, loop, ro),
          roundPath(x0 + lx + t, y0 + ly + t, h, h, ri),
        ),
      );
    }
  }
  const span = p2 + t - p1;
  for (const p of [p1, p2]) {
    parts.push(roundRect(x0 + p1, y0 + p, span, t, 0));
    parts.push(roundRect(x0 + p, y0 + p1, t, span, 0));
  }
  return {
    inside: (px, py) => parts.some((part) => part.inside(px, py)),
    svg: (fill) => parts.map((part) => part.svg(fill)).join(""),
  };
}

// The classic ⌘ as one stroked path: inner square of half-size a, loops of radius r.
function strokeCmd(cx, cy, a, r, w) {
  const L = cx - a,
    R = cx + a,
    T = cy - a,
    B = cy + a;
  const segments = [
    [L - r, T, R + r, T],
    [R, T - r, R, B + r],
    [L - r, B, R + r, B],
    [L, T - r, L, B + r],
  ];
  // Each loop leaves out the quarter that faces the middle of the glyph.
  const loops = [
    [R + r, T - r, -1, 1],
    [R + r, B + r, -1, -1],
    [L - r, B + r, 1, -1],
    [L - r, T - r, 1, 1],
  ];
  const segmentDistance = (px, py, [x1, y1, x2, y2]) => {
    const dx = x2 - x1,
      dy = y2 - y1;
    const u = Math.max(
      0,
      Math.min(1, ((px - x1) * dx + (py - y1) * dy) / (dx * dx + dy * dy)),
    );
    return Math.hypot(px - (x1 + u * dx), py - (y1 + u * dy));
  };
  const d = [
    `M${L - r} ${T}H${R + r}A${r} ${r} 0 1 0 ${R} ${T - r}`,
    `V${B + r}A${r} ${r} 0 1 0 ${R + r} ${B}`,
    `H${L - r}A${r} ${r} 0 1 0 ${L} ${B + r}`,
    `V${T - r}A${r} ${r} 0 1 0 ${L - r} ${T}Z`,
  ].join("");
  return {
    inside(px, py) {
      for (const segment of segments)
        if (segmentDistance(px, py, segment) <= w / 2) return true;
      for (const [lx, ly, sx, sy] of loops) {
        if ((px - lx) * sx > 0 && (py - ly) * sy > 0) continue;
        if (Math.abs(Math.hypot(px - lx, py - ly) - r) <= w / 2) return true;
      }
      return false;
    },
    svg: (stroke) =>
      `<path d="${d}" fill="none" stroke="${stroke}" stroke-width="${w}" stroke-linejoin="round"/>`,
  };
}

// The sizes drawn on the pixel grid. Each body is one pixel narrower than the icon so the ⌘,
// which has an odd width, sits in its middle.
const GRID = {
  16: { body: [0, 0, 15, 16, 2.5], cmd: [2, 1, 1, 2, 3, 0.75], cut: [13, 1] },
  20: { body: [0, 0, 19, 20, 3], cmd: [3, 2, 1, 3, 3, 0.9], cut: [17, 1] },
  24: { body: [0, 0, 23, 24, 4], cmd: [4, 2, 2, 2, 3, 1], cut: [19, 2] },
  32: { body: [0, 0, 31, 32, 5.5], cmd: [5, 2, 2, 4, 5, 1], cut: [25, 2] },
  40: { body: [0, 0, 39, 40, 7], cmd: [6, 2, 3, 5, 5, 1], cut: [31, 3] },
  48: { body: [0, 0, 47, 48, 8.5], cmd: [8, 3, 3, 6, 7, 1], cut: [37, 3] },
};

// The large sizes scale this 256-pixel drawing.
function master(size) {
  const k = size / 256;
  return {
    body: roundRect(24 * k, 24 * k, 208 * k, 208 * k, 46 * k),
    cmd: strokeCmd(128 * k, 104 * k, 19 * k, 17 * k, 14 * k),
    cut: roundRect(24 * k, 184 * k, 208 * k, 10 * k, 0),
  };
}

function shapes(size) {
  const grid = GRID[size];
  if (!grid) return master(size);
  const [x, y, w, h, r] = grid.body;
  const [cutY, cutH] = grid.cut;
  return {
    body: roundRect(x, y, w, h, r),
    cmd: gridCmd(...grid.cmd),
    cut: roundRect(x, cutY, w, cutH, 0),
  };
}

// Coverage of each pixel: [face, mark], where the mark is the ⌘ or the cut inside the body.
function measure(size) {
  const { body, cmd, cut } = shapes(size);
  const out = [];
  const n = SAMPLES * SAMPLES;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let face = 0;
      let mark = 0;
      for (let sy = 0; sy < SAMPLES; sy++) {
        for (let sx = 0; sx < SAMPLES; sx++) {
          const px = x + (sx + 0.5) / SAMPLES;
          const py = y + (sy + 0.5) / SAMPLES;
          if (!body.inside(px, py)) continue;
          if (cmd.inside(px, py) || cut.inside(px, py)) mark++;
          else face++;
        }
      }
      out.push([face / n, mark / n]);
    }
  }
  return out;
}

// The app icon as straight-alpha RGBA: a blue key with a white ⌘ and cut.
function appPixels(size) {
  const rgba = Buffer.alloc(size * size * 4);
  measure(size).forEach(([face, mark], i) => {
    const alpha = face + mark;
    if (alpha === 0) return;
    for (let c = 0; c < 3; c++) {
      rgba[i * 4 + c] = Math.round((BLUE[c] * face + WHITE[c] * mark) / alpha);
    }
    rgba[i * 4 + 3] = Math.round(alpha * 255);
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
function png(size, rgba) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header.set([8, 6, 0, 0, 0], 8);
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++)
    rgba.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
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
function appSvg(size, viewBox) {
  const { body, cmd, cut } = shapes(size);
  const blue = `#${BLUE.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
  return svg(
    size,
    `<clipPath id="key">${body.svg("#000")}</clipPath><g clip-path="url(#key)">${body.svg(blue)}${cmd.svg("#fff")}${cut.svg("#fff")}</g>`,
    viewBox,
  );
}
function traySvg(size) {
  const { body, cmd, cut } = shapes(size);
  return svg(
    size,
    `<mask id="cut"><rect width="${size}" height="${size}" fill="#fff"/>${cmd.svg("#000")}${cut.svg("#000")}</mask><g mask="url(#cut)">${body.svg("currentColor")}</g>`,
  );
}

// One character per pixel: "." is clear, then 1 to f in sixteenths of full coverage.
function trayRows(size) {
  const levels = measure(size).map(([face]) => Math.round(face * 15));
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

mkdirSync(join(root, "crates", "rekey", "src", "tray"), { recursive: true });
for (const size of ICO_SIZES)
  writeFileSync(join(here, `app-${size}.svg`), appSvg(size));
for (const size of TRAY_SIZES)
  writeFileSync(join(here, `tray-${size}.svg`), traySvg(size));
// The web copy is cropped to the key so it fills a favicon or the settings header.
const web = appSvg(256, "24 24 208 208");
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
