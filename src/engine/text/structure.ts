import type { PageText, TextRun } from "../pdf/pdfjs";

/*
 * Reading-order reconstruction from positioned text runs: lines,
 * paragraphs, headings, lists and simple tables. Used by the PDF → Word,
 * Markdown, Text and Excel converters.
 */

export interface Line {
  text: string;
  x: number;
  y: number;
  right: number;
  size: number;
  bold: boolean;
  italic: boolean;
  runs: TextRun[];
}

export type Structured =
  | { kind: "heading"; level: 1 | 2 | 3; text: string }
  | { kind: "para"; text: string; bold?: boolean }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "pagebreak"; page: number };

/** Builds a line from runs on one baseline, inserting spaces at visible gaps. */
function makeLine(runs: TextRun[]): Line {
  const sorted = [...runs].sort((a, b) => a.x - b.x);
  let text = "";
  let end = -Infinity;
  for (const r of sorted) {
    const gap = r.x - end;
    if (text && gap > r.size * 0.18 && !text.endsWith(" ") && !r.text.startsWith(" ")) text += " ";
    text += r.text;
    end = Math.max(end, r.x + r.w);
  }
  const chars = sorted.reduce((s, r) => s + r.text.length, 0) || 1;
  return {
    text: text.replace(/\s+/g, " ").trim(),
    x: sorted[0]!.x,
    y: sorted.reduce((s, r) => s + r.y * r.text.length, 0) / chars,
    right: end,
    size: sorted.reduce((s, r) => s + r.size * r.text.length, 0) / chars,
    bold: sorted.filter((r) => r.bold).reduce((s, r) => s + r.text.length, 0) / chars > 0.6,
    italic: sorted.filter((r) => r.italic).reduce((s, r) => s + r.text.length, 0) / chars > 0.6,
    runs: sorted,
  };
}

/** Runs grouped by baseline (tolerating small jitter), top to bottom. */
function baselines(page: PageText): TextRun[][] {
  const runs = [...page.runs].filter((r) => r.text.trim() || r.text === " ").sort((a, b) => a.y - b.y || a.x - b.x);
  const groups: { y: number; size: number; runs: TextRun[] }[] = [];
  for (const r of runs) {
    const g = groups.find((l) => Math.abs(l.y - r.y) < Math.max(2, Math.min(l.size, r.size) * 0.45));
    if (g) g.runs.push(r);
    else groups.push({ y: r.y, size: r.size, runs: [r] });
  }
  return groups.map((g) => g.runs.sort((a, b) => a.x - b.x));
}

/** Pieces of a baseline separated by gaps wider than about one em: column text or table cells. */
function segmentsOf(page: PageText): Line[] {
  const out: Line[] = [];
  for (const runs of baselines(page)) {
    let cur: TextRun[] = [];
    let end = -Infinity;
    for (const r of runs) {
      if (cur.length && r.x - end > Math.max(6, r.size * 1.0)) {
        out.push(makeLine(cur));
        cur = [];
      }
      cur.push(r);
      end = Math.max(end, r.x + r.w);
    }
    if (cur.length) out.push(makeLine(cur));
  }
  return out.filter((l) => l.text);
}

const median = (xs: number[]) => {
  if (!xs.length) return 0;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)]!;
};

/**
 * Finds a vertical gutter between columns of running text: an x interval that
 * almost no segment crosses, with enough prose on each side, side by side.
 * Tables are left alone, because their cells are short.
 */
function findGutter(segs: Line[]): { left: number; right: number } | null {
  if (segs.length < 6) return null;
  const lo = Math.floor(Math.min(...segs.map((s) => s.x)));
  const hi = Math.ceil(Math.max(...segs.map((s) => s.right)));
  if (hi - lo < 60) return null;
  const cover = new Uint16Array(hi - lo + 1);
  // Lines wider than most of the text area (titles, captions, footers) are read in place and do not hide a gutter.
  const narrow = segs.filter((s) => s.right - s.x < (hi - lo) * 0.6);
  for (const s of narrow) for (let x = Math.max(lo, Math.floor(s.x)); x <= Math.min(hi, Math.ceil(s.right)); x++) cover[x - lo]!++;
  const size = median(segs.map((s) => s.size)) || 10;
  // A few lines may cross the gutter (headings, captions); they are read in place.
  const allowed = Math.floor(narrow.length * 0.08);
  let best: { left: number; right: number; score: number } | null = null;
  let start = -1;
  for (let i = 0; i <= cover.length; i++) {
    const free = i < cover.length && cover[i]! <= allowed;
    if (free && start < 0) start = i;
    if (!free && start >= 0) {
      const left = lo + start;
      const right = lo + i - 1;
      const width = right - left;
      if (start > 0 && i < cover.length && width >= Math.max(8, size * 0.8)) {
        const l = segs.filter((s) => s.right <= left + 1);
        const r = segs.filter((s) => s.x >= right - 1);
        const prose = (side: Line[]) => side.length >= 3 && median(side.map((s) => s.text.length)) >= 14;
        const top = (side: Line[]) => Math.min(...side.map((s) => s.y));
        const bottom = (side: Line[]) => Math.max(...side.map((s) => s.y));
        const overlap = l.length && r.length ? Math.min(bottom(l), bottom(r)) - Math.max(top(l), top(r)) : -1;
        const span = l.length && r.length ? Math.min(bottom(l) - top(l), bottom(r) - top(r)) : 0;
        if (prose(l) && prose(r) && overlap > 0 && overlap >= span * 0.3 && (!best || width > best.score)) best = { left, right, score: width };
      }
      start = -1;
    }
  }
  return best ? { left: best.left, right: best.right } : null;
}

/** Segments in reading order: columns top to bottom, left to right, with full-width lines in between. */
function readingOrder(segs: Line[], depth = 0): Line[][] {
  const byY = [...segs].sort((a, b) => a.y - b.y || a.x - b.x);
  const gutter = depth < 4 ? findGutter(byY) : null;
  if (!gutter) return [byY];
  const blocks: Line[][] = [];
  let region: Line[] = [];
  const flushRegion = () => {
    if (!region.length) return;
    const left = region.filter((s) => s.x < gutter.left);
    const right = region.filter((s) => s.x >= gutter.left);
    blocks.push(...readingOrder(left, depth + 1), ...readingOrder(right, depth + 1));
    region = [];
  };
  for (const s of byY) {
    const crosses = s.x < gutter.left && s.right > gutter.right;
    if (crosses) {
      flushRegion();
      blocks.push([s]);
    } else region.push(s);
  }
  flushRegion();
  return blocks.filter((b) => b.length);
}

/** Lines in reading order. Multi-column pages are read column by column. */
function linesOf(page: PageText): Line[] {
  const out: Line[] = [];
  for (const block of readingOrder(segmentsOf(page))) {
    // Within a block, pieces on the same baseline form one line again.
    const rows: Line[][] = [];
    for (const s of block) {
      const row = rows.find((r) => Math.abs(r[0]!.y - s.y) < Math.max(2, Math.min(r[0]!.size, s.size) * 0.45));
      if (row) row.push(s);
      else rows.push([s]);
    }
    for (const row of rows.sort((a, b) => a[0]!.y - b[0]!.y)) out.push(makeLine(row.flatMap((s) => s.runs)));
  }
  return out.filter((l) => l.text);
}

/** Lines repeated at the same place on most pages: running headers, footers, page numbers. */
function furniture(pages: Line[][]): Set<string> {
  const key = (l: Line) => `${Math.round(l.y / 4)}|${l.text.replace(/\d+/g, "#").toLowerCase()}`;
  const counts = new Map<string, number>();
  if (pages.length < 3) return new Set();
  for (const lines of pages) {
    const seen = new Set<string>();
    for (const l of lines) seen.add(key(l));
    for (const k of seen) counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  const out = new Set<string>();
  for (const [k, n] of counts) if (n >= Math.max(3, pages.length * 0.5)) out.add(k);
  return out;
}

const BULLET = /^([•◦▪▫‣⁃●○■□–—\-*·])\s+/u;
const ORDERED = /^(\(?\d{1,3}[.)]|\(?[a-z][.)]|[ivx]{1,5}[.)])\s+/i;

function bodySize(pages: Line[][]): number {
  const hist = new Map<number, number>();
  for (const lines of pages) for (const l of lines) hist.set(Math.round(l.size * 2) / 2, (hist.get(Math.round(l.size * 2) / 2) ?? 0) + l.text.length);
  let best = 10;
  let max = 0;
  for (const [s, n] of hist) if (n > max) (max = n), (best = s);
  return best;
}

/** Paragraphs, headings and lists in reading order. */
export function structure(pages: PageText[], { pageBreaks = true } = {}): Structured[] {
  const allLines = pages.map(linesOf);
  const skip = furniture(allLines);
  const key = (l: Line) => `${Math.round(l.y / 4)}|${l.text.replace(/\d+/g, "#").toLowerCase()}`;
  const body = bodySize(allLines);
  const larger = [...new Set(allLines.flat().map((l) => Math.round(l.size)).filter((s) => s >= body * 1.18))].sort((a, b) => b - a);
  const levelOf = (l: Line): 1 | 2 | 3 | 0 => {
    const r = Math.round(l.size);
    if (r >= body * 1.18 && l.text.length < 160) return Math.min(3, larger.indexOf(r) + 1) as 1 | 2 | 3;
    if (l.bold && l.text.length < 90 && !/[.:;,]$/.test(l.text) && l.size >= body * 0.98) return 3;
    return 0;
  };

  const out: Structured[] = [];
  allLines.forEach((lines, pi) => {
    if (pi > 0 && pageBreaks) out.push({ kind: "pagebreak", page: pi + 1 });
    let para: { text: string; last: Line; bold: boolean } | null = null;
    let list: Extract<Structured, { kind: "list" }> | null = null;
    const flush = () => {
      if (para) out.push({ kind: "para", text: para.text, ...(para.bold ? { bold: true } : {}) });
      para = null;
    };
    const flushList = () => {
      if (list) out.push(list);
      list = null;
    };
    // The commonest baseline gap between body lines is the line pitch;
    // anything noticeably larger separates paragraphs.
    const pitch = linePitch(lines);
    for (const l of lines) {
      if (skip.has(key(l))) continue;
      const level = levelOf(l);
      if (level) {
        flush();
        flushList();
        const prev = out.at(-1);
        // Multi-line headings: same level directly following.
        if (prev?.kind === "heading" && prev.level === level && prev.text.length < 120) prev.text += ` ${l.text}`;
        else out.push({ kind: "heading", level, text: l.text });
        continue;
      }
      const bullet = BULLET.exec(l.text);
      const ordered = !bullet && ORDERED.exec(l.text);
      if (bullet || ordered) {
        flush();
        const isOrdered = Boolean(ordered);
        if (!list || list.ordered !== isOrdered) {
          flushList();
          list = { kind: "list", ordered: isOrdered, items: [] };
        }
        list.items.push(l.text.slice((bullet || (ordered as RegExpExecArray))[0].length));
        para = null;
        continue;
      }
      // Continuation of a list item: indented line right after it.
      if (list && !para) {
        const lastItem = list.items.length - 1;
        if (lastItem >= 0 && l.x > (lines[0]?.x ?? 0) + 4) {
          list.items[lastItem] = join(list.items[lastItem]!, l.text);
          continue;
        }
        flushList();
      }
      if (para) {
        const gap = l.y - para.last.y;
        const lineHeight = para.last.size * 1.25;
        const sameStyle = Math.abs(l.size - para.last.size) < 1;
        const indented = l.x - para.last.x > l.size * 1.5;
        const prevShort = para.last.right < (lines.reduce((m, x) => Math.max(m, x.right), 0) * 0.7) && /[.!?:"”)]$/.test(para.last.text);
        const limit = pitch ? pitch * 1.12 + 0.5 : lineHeight * 1.6;
        if (gap > 0 && gap < limit && sameStyle && !indented && !prevShort) {
          para.text = join(para.text, l.text);
          para.last = l;
          para.bold &&= l.bold;
          continue;
        }
        flush();
      }
      para = { text: l.text, last: l, bold: l.bold };
    }
    flush();
    flushList();
  });
  return out;
}

function linePitch(lines: Line[]): number {
  const counts = new Map<number, number>();
  for (let i = 1; i < lines.length; i++) {
    const a = lines[i - 1]!;
    const b = lines[i]!;
    if (Math.abs(a.size - b.size) > 0.5) continue;
    const g = Math.round(b.y - a.y);
    if (g > 0 && g < a.size * 3) counts.set(g, (counts.get(g) ?? 0) + 1);
  }
  let best = 0;
  let max = 0;
  for (const [g, n] of counts) if (n > max || (n === max && g < best)) (max = n), (best = g);
  return max >= 2 ? best : 0;
}

/** Joins wrapped lines, undoing end-of-line hyphenation. */
export function join(a: string, b: string): string {
  if (/[a-z]-$/i.test(a) && /^[a-z]/.test(b)) return a.slice(0, -1) + b;
  if (/[　-鿿가-힯]$/.test(a)) return a + b;
  return `${a} ${b}`;
}

/** Plain text of a page in reading order, line by line. */
export function pagePlainText(page: PageText): string {
  return linesOf(page)
    .map((l) => l.text)
    .join("\n");
}

/* --------------------------------------------------------------- tables */

/**
 * Turns each page into rows of cells: runs separated by wide gaps become
 * cells, and cells are assigned to columns found from the x-ranges cells
 * occupy across rows, so right-aligned numbers and centred values stay in
 * one column even though their left edges differ.
 */
export function tableRows(page: PageText): string[][] {
  const lines = linesOf(page);
  type Cell = { x: number; right: number; text: string };
  const rows: Cell[][] = lines.map((l) => {
    const cells: Cell[] = [];
    let cur: Cell | null = null;
    let end = -Infinity;
    for (const r of l.runs) {
      if (!r.text.trim()) {
        end = Math.max(end, r.x + r.w);
        continue;
      }
      const gap = r.x - end;
      if (!cur || gap > Math.max(r.size * 1.2, 8)) {
        cur = { x: r.x, right: r.x + r.w, text: r.text.trim() };
        cells.push(cur);
      } else {
        cur.text += (gap > r.size * 0.18 ? " " : "") + r.text.trim();
        cur.right = Math.max(cur.right, r.x + r.w);
      }
      end = Math.max(end, r.x + r.w);
    }
    return cells;
  });
  const columns = tableColumns(rows);
  return rows.map((cells) => {
    const out: string[] = Array(columns.length).fill("");
    for (const c of cells) {
      // The column this cell overlaps most; a cell left of every column goes in the first.
      let best = 0;
      let bestOverlap = -Infinity;
      columns.forEach((col, i) => {
        const overlap = Math.min(c.right, col.right) - Math.max(c.x, col.x);
        if (overlap > bestOverlap) (bestOverlap = overlap), (best = i);
      });
      out[best] = out[best] ? `${out[best]} ${c.text}` : c.text;
    }
    return out;
  });
}

/** Column x-ranges: union of the spans of cells from multi-cell rows that overlap. */
function tableColumns(rows: { x: number; right: number }[][]): { x: number; right: number }[] {
  const multi = rows.filter((r) => r.length > 1).flat();
  const all = rows.flat();
  if (!all.length) return [];
  const lo = Math.min(...all.map((c) => c.x));
  const hi = Math.max(...all.map((c) => c.right));
  // Wide cells (titles, notes) would join every column together; they are placed afterwards.
  const spans = (multi.length ? multi : all).filter((c) => c.right - c.x < (hi - lo) * 0.45 || !multi.length).sort((a, b) => a.x - b.x);
  const cols: { x: number; right: number }[] = [];
  for (const c of spans) {
    const last = cols.at(-1);
    if (last && c.x < last.right - 1) last.right = Math.max(last.right, c.right);
    else cols.push({ x: c.x, right: c.right });
  }
  return cols.length ? cols : [{ x: lo, right: hi }];
}
