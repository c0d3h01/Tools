/**
 * Tool marks: one per tool, drawn like the T-square logo on its 64-unit grid.
 * Solid, square-cornered shapes inside 12–52; `d` is the shape (nonzero fill:
 * solids run clockwise, holes counter-clockwise), `t` is the optional ruler of
 * ticks cut into one edge, drawn only when the mark is large enough to read it.
 *
 * Grammar: "X to PDF" tools are an outlined sheet holding the source; "PDF to X"
 * tools are a solid sheet with it cut out. Every sheet has the ruler down its
 * right edge, like the logo's blade.
 */

type Pt = [number, number];

/** A solid rectangle (clockwise). */
const r = (x: number, y: number, w: number, h: number) => `M${x} ${y}h${w}v${h}h${-w}z`;
/** A rectangular hole (counter-clockwise). */
const hr = (x: number, y: number, w: number, h: number) => `M${x} ${y}v${h}h${w}v${-h}z`;
/** A polygon wound clockwise (solid) or counter-clockwise (hole), whatever order the points come in. */
function poly(hole: boolean, ...n: number[]) {
  const pts: Pt[] = [];
  for (let i = 0; i < n.length; i += 2) pts.push([n[i]!, n[i + 1]!]);
  const area = pts.reduce((a, [x, y], i) => {
    const [x2, y2] = pts[(i + 1) % pts.length]!;
    return a + (x * y2 - x2 * y);
  }, 0);
  // y points down, so a positive shoelace sum is clockwise on screen.
  if (area > 0 === hole) pts.reverse();
  return `M${pts.map(([x, y]) => `${x} ${y}`).join("L")}z`;
}
const p = (...n: number[]) => poly(false, ...n);
const hp = (...n: number[]) => poly(true, ...n);
/** A frame: a solid rectangle with a rectangular hole `t` units in. */
const frame = (x: number, y: number, w: number, h: number, t = 6) => r(x, y, w, h) + hr(x + t, y + t, w - 2 * t, h - 2 * t);
/** Rotate points about the centre of the tile. */
function rot(deg: number, ...n: number[]) {
  const a = (deg * Math.PI) / 180;
  const out: number[] = [];
  for (let i = 0; i < n.length; i += 2) {
    const x = n[i]! - 32;
    const y = n[i + 1]! - 32;
    out.push(+(32 + x * Math.cos(a) - y * Math.sin(a)).toFixed(2), +(32 + x * Math.sin(a) + y * Math.cos(a)).toFixed(2));
  }
  return out;
}

/** Ruler ticks cut leftward from a vertical edge at `x`, starting at `y`. Long and short alternate, as on the logo. */
function ticksV(x: number, y: number, n: number) {
  let d = "";
  for (let i = 0; i < n; i++) d += i % 2 ? r(x - 3, y + i * 4.25 + 0.25, 3, 1.5) : r(x - 4.5, y + i * 4.25, 4.5, 2);
  return d;
}
/** Ruler ticks cut downward from a horizontal edge at `y`, starting at `x`. */
function ticksH(x: number, y: number, n: number) {
  let d = "";
  for (let i = 0; i < n; i++) d += i % 2 ? r(x + i * 4.25 + 0.25, y, 1.5, 3) : r(x + i * 4.25, y, 2, 4.5);
  return d;
}

/* Shared parts */
const SHEET = frame(14, 12, 36, 40); // hole: 20–44 × 18–46
const SHEET_SOLID = r(14, 12, 36, 40);
const SHEET_TICKS = ticksV(50, 16, 8);
const CORNERS = // four scan corners
  p(12, 12, 24, 12, 24, 17, 17, 17, 17, 24, 12, 24) +
  p(40, 12, 52, 12, 52, 24, 47, 24, 47, 17, 40, 17) +
  p(12, 40, 17, 40, 17, 47, 24, 47, 24, 52, 12, 52) +
  p(47, 40, 52, 40, 52, 52, 40, 52, 40, 47, 47, 47);
const CROP = p(18, 12, 24, 12, 24, 34, 52, 34, 52, 40, 18, 40) + p(12, 18, 46, 18, 46, 52, 40, 52, 40, 24, 12, 24);
const MOUNTAIN = [20, 44, 28, 32, 33, 38, 37, 34, 44, 44];

/* Letters, sized for the sheet's hole (x 20–44, y 18–46) */
const W = [22, 22, 26, 22, 28, 34, 30.5, 26, 33.5, 26, 36, 34, 38, 22, 42, 22, 38, 42, 34, 42, 32, 33, 30, 42, 26, 42];
const X = [23, 22, 28, 22, 32, 28.5, 36, 22, 41, 22, 34.5, 32, 41, 42, 36, 42, 32, 35.5, 28, 42, 23, 42, 29.5, 32];
const P = [25, 22, 36, 22, 40, 26, 40, 31, 36, 35, 30, 35, 30, 42, 25, 42];
const P_COUNTER = [30, 26.5, 35, 26.5, 35, 30.5, 30, 30.5];
const CHEV_L = [28, 23, 31, 26, 26, 32, 31, 38, 28, 41, 21, 32];
const CHEV_R = [36, 23, 43, 32, 36, 41, 33, 38, 38, 32, 33, 26];
const BRACE_L = [24, 12, 28, 12, 28, 17, 25, 17, 25, 28, 21, 32, 25, 36, 25, 47, 28, 47, 28, 52, 24, 52, 20, 48, 20, 37, 14, 32, 20, 27, 20, 16];
const mirror = (n: number[]) => n.map((v, i) => (i % 2 ? v : 64 - v));
/** Shift a point list by dx, dy and scale it about (cx, cy). */
const fit = (n: number[], s: number, cx: number, cy: number, dx = 0, dy = 0) => n.map((v, i) => +((i % 2 ? cy + (v - cy) * s + dy : cx + (v - cx) * s + dx)).toFixed(2));

const SHEET_ROT = (deg: number) => p(...rot(deg, 14, 12, 50, 12, 50, 52, 14, 52)) + hp(...rot(deg, 20, 18, 44, 18, 44, 46, 20, 46));
const TABLE = r(12, 14, 20, 36) + hr(16, 18, 12, 6) + hr(16, 28, 12, 6) + hr(16, 38, 12, 8);

export interface Mark {
  d: string;
  t?: string;
}

export const MARKS: Record<string, Mark> = {
  /* Organize */
  merge: { d: p(12, 20, 24, 32, 12, 44) + p(52, 20, 40, 32, 52, 44) + r(26.5, 13, 11, 38), t: ticksV(37.5, 16, 8) },
  split: { d: r(12, 13, 16, 38) + r(36, 13, 16, 38), t: ticksV(28, 16, 8) },
  "remove-pages": { d: SHEET + r(24, 29.5, 16, 5), t: SHEET_TICKS },
  "extract-pages": { d: SHEET + p(32, 21, 40, 30, 35, 30, 35, 43, 29, 43, 29, 30, 24, 30), t: SHEET_TICKS },
  rotate: { d: SHEET_ROT(-15) },
  crop: { d: CROP },
  "n-up": { d: r(12, 12, 18, 18) + r(34, 12, 18, 18) + r(12, 34, 18, 18) + r(34, 34, 18, 18), t: ticksV(30, 15, 3) },
  booklet: { d: p(12, 16, 30, 20, 30, 50, 12, 46) + p(34, 20, 52, 16, 52, 46, 34, 50) },

  /* Optimize */
  compress: { d: r(12, 13, 40, 11) + r(12, 40, 40, 11) + r(22, 28, 20, 8), t: ticksH(26, 28, 3) },
  repair: { d: SHEET + r(29, 23, 6, 18) + r(23, 29, 18, 6), t: SHEET_TICKS },
  ocr: { d: CORNERS + r(22, 24, 20, 4) + r(22, 30, 20, 4) + r(22, 36, 13, 4) },
  pdfa: { d: r(12, 13, 40, 9) + r(15, 25, 34, 27) + hr(26, 31, 12, 5), t: ticksH(16, 13, 8) },
  flatten: { d: r(16, 13, 32, 5) + r(14, 22, 36, 5) + r(12, 32, 40, 20), t: ticksH(16, 32, 8) },

  /* Convert: outlined sheet = into PDF, solid sheet = out of PDF */
  "jpg-to-pdf": { d: frame(12, 13, 40, 38) + p(18, 45, 28, 33, 34, 40, 39, 35, 46, 43, 46, 45) + r(37, 22, 6, 6), t: ticksH(16, 13, 6) },
  "scan-to-pdf": { d: CORNERS + r(24, 20, 16, 24) },
  "word-to-pdf": { d: SHEET + p(...W), t: SHEET_TICKS },
  "powerpoint-to-pdf": { d: SHEET + p(...P) + hp(...P_COUNTER), t: SHEET_TICKS },
  "excel-to-pdf": { d: SHEET + p(...X), t: SHEET_TICKS },
  "html-to-pdf": { d: SHEET + p(...CHEV_L) + p(...CHEV_R), t: SHEET_TICKS },
  "pdf-to-jpg": { d: SHEET_SOLID + hp(...MOUNTAIN) + hr(36, 19, 6, 6), t: SHEET_TICKS },
  "pdf-to-word": { d: SHEET_SOLID + hp(...W), t: SHEET_TICKS },
  "pdf-to-powerpoint": { d: SHEET_SOLID + hp(...P) + p(...P_COUNTER), t: SHEET_TICKS },
  "pdf-to-excel": { d: SHEET_SOLID + hp(...X), t: SHEET_TICKS },
  "pdf-to-text": { d: SHEET_SOLID + hr(20, 20, 24, 4) + hr(20, 27, 24, 4) + hr(20, 34, 24, 4) + hr(20, 41, 14, 4), t: SHEET_TICKS },
  "pdf-to-markdown": { d: SHEET_SOLID + hp(19, 40, 19, 24, 23, 24, 26.5, 30, 30, 24, 34, 24, 34, 40, 30, 40, 30, 31, 26.5, 36, 23, 31, 23, 40) + hp(37, 24, 41, 24, 41, 33, 45, 33, 39, 40, 33, 33, 37, 33), t: SHEET_TICKS },
  "extract-images": { d: r(20, 12, 24, 4) + r(16, 18, 32, 4) + r(12, 24, 40, 28) + hp(17, 47, 26, 35, 32, 41, 37, 36, 47, 47), t: ticksH(16, 24, 8) },

  /* Edit */
  "page-numbers": { d: SHEET + p(26, 25, 31, 21, 36, 21, 36, 43, 31, 43, 31, 28, 28, 29.5), t: SHEET_TICKS },
  watermark: { d: SHEET_SOLID + hp(20, 40, 44, 24, 44, 30, 20, 46), t: SHEET_TICKS },
  metadata: { d: SHEET + r(29.5, 22, 5, 5) + r(29.5, 29, 5, 13), t: SHEET_TICKS },
  "fill-form": { d: SHEET + r(23, 23, 8, 8) + r(34, 25, 8, 4) + r(23, 35, 8, 8) + r(34, 37, 8, 4), t: SHEET_TICKS },
  "export-form": { d: SHEET_SOLID + hr(20, 19, 24, 6) + hr(20, 29, 24, 6) + hp(26, 39, 38, 39, 32, 46), t: SHEET_TICKS },

  /* Secure */
  protect: { d: p(19, 12, 45, 12, 45, 30, 38, 30, 38, 19, 26, 19, 26, 30, 19, 30) + r(13, 30, 38, 22) + hr(29, 36, 6, 10), t: ticksV(51, 33.5, 4) },
  unlock: { d: r(19, 12, 22, 7) + r(19, 19, 7, 11) + r(34, 19, 7, 4) + r(13, 30, 38, 22) + hr(29, 36, 6, 10), t: ticksV(51, 33.5, 4) },
  redact: { d: SHEET + r(24, 22, 16, 3) + r(22, 29, 20, 7) + r(24, 40, 12, 3), t: SHEET_TICKS },
  compare: { d: r(12, 12, 17, 40) + frame(35, 12, 17, 40, 5), t: ticksV(29, 16, 8) },

  /* Images */
  "compress-image": { d: r(12, 13, 40, 9) + r(12, 42, 40, 9) + r(18, 26, 28, 12) + hp(21, 36, 28, 29, 32, 33, 36, 30, 43, 36) },
  "resize-image": { d: frame(12, 12, 40, 40, 5) + r(17, 31, 16, 16), t: ticksH(16, 12, 8) },
  "convert-image": { d: r(14, 18, 26, 6) + p(38, 12, 50, 21, 38, 30) + r(24, 40, 26, 6) + p(26, 34, 14, 43, 26, 52) },
  "crop-image": { d: CROP + p(26, 33, 31, 27, 34, 30, 36, 28, 39, 33) },
  "rotate-image": { d: SHEET_ROT(15) + p(...rot(15, ...MOUNTAIN)) },
  "clean-image": { d: p(32, 12, 50, 18, 50, 32, 32, 52, 14, 32, 14, 18) + hr(23, 28, 18, 5) },
  "make-favicon": { d: r(12, 26, 26, 26) + r(41, 41, 11, 11) + r(43, 31, 7, 7) },

  /* Files & data */
  "hash-file": { d: r(21, 12, 6, 40) + r(37, 12, 6, 40) + r(12, 21, 40, 6) + r(12, 37, 40, 6) },
  "zip-files": { d: r(12, 12, 40, 40) + hr(26, 14, 6, 4) + hr(32, 20, 6, 4) + hr(26, 26, 6, 4) + hr(32, 32, 6, 4) + hr(27, 39, 10, 9), t: ticksV(52, 16, 8) },
  unzip: { d: frame(12, 12, 40, 40) + r(26, 19, 6, 4) + r(32, 25, 6, 4) + r(26, 31, 6, 4) + r(27, 37, 10, 7), t: ticksV(52, 16, 8) },
  base64: { d: frame(14, 16, 14, 32, 5) + p(36, 20, 42, 16, 47, 16, 47, 48, 42, 48, 42, 23, 38, 24) },
  "format-json": { d: p(...BRACE_L) + p(...mirror(BRACE_L)) + r(29, 29, 6, 6) },
  "csv-to-json": { d: TABLE + p(...fit(mirror(BRACE_L), 0.9, 44, 32)) },
  "json-to-csv": { d: p(...fit(BRACE_L, 0.9, 20, 32)) + r(32, 14, 20, 36) + hr(36, 18, 12, 6) + hr(36, 28, 12, 6) + hr(36, 38, 12, 8) },
  "qr-code": {
    d:
      frame(12, 12, 16, 16, 4) + r(18, 18, 4, 4) +
      frame(36, 12, 16, 16, 4) + r(42, 18, 4, 4) +
      frame(12, 36, 16, 16, 4) + r(18, 42, 4, 4) +
      r(36, 36, 6, 6) + r(46, 36, 6, 6) + r(41, 41, 6, 6) + r(36, 46, 6, 6) + r(46, 46, 6, 6),
  },
};
