import { PDFDocument, type PDFEmbeddedPage, PDFName, PDFNumber, type PDFPage, degrees, rgb } from "@cantoo/pdf-lib";
import { invalid, throwIfAborted } from "../errors";
import { encryptionNote, openPdf, savePdf } from "../pdf/open";
import { carryForms, remapOutline } from "../pdf/carry";
import { type OutlineItem, readOutline, writeOutline } from "../pdf/outline";
import { paperSize } from "../pdf/paper";
import { bundle, file, named, sanitize, stem } from "../util/files";
import { describePages, parsePageList, parseRangeGroups, range } from "../util/pages";
import type { ToolRun } from "../types";

const num = (v: unknown, fallback: number) => (Number.isFinite(Number(v)) && v !== "" ? Number(v) : fallback);

/** Copies pages (by index) from `src` into a new document, with their form fields and bookmarks. */
async function subset(src: PDFDocument, indices: number[]) {
  const out = await PDFDocument.create();
  const pages = await out.copyPages(src, indices);
  pages.forEach((p) => out.addPage(p));
  const title = src.getTitle();
  if (title) out.setTitle(title);
  carryForms(out, [src]);
  const firstCopy = new Map<number, number>();
  indices.forEach((old, i) => firstCopy.has(old) || firstCopy.set(old, i));
  writeOutline(out, remapOutline(src, (old) => firstCopy.get(old)));
  return out;
}

export const merge: ToolRun = async (files, options, { progress, signal }) => {
  if (files.length < 2) throw invalid("Add at least two PDFs to merge.");
  const out = await PDFDocument.create();
  const outline: OutlineItem[] = [];
  const sources: PDFDocument[] = [];
  for (const [i, f] of files.entries()) {
    throwIfAborted(signal);
    progress({ value: i / files.length, label: `Adding ${f.name}` });
    const src = await openPdf(f, options.password);
    sources.push(src);
    const start = out.getPageCount();
    const pages = await out.copyPages(src, src.getPageIndices());
    pages.forEach((p) => out.addPage(p));
    // Each file's own bookmarks go under a bookmark named after the file.
    const own = remapOutline(src, (old) => start + old);
    outline.push({ title: stem(f.name), pageIndex: start, ...(own.length ? { children: own } : {}) });
  }
  const fields = carryForms(out, sources);
  if (options.addBookmarks !== false) writeOutline(out, outline);
  out.setTitle(`${stem(files[0]!.name)} (merged)`);
  progress({ label: "Saving" });
  const bytes = await savePdf(out);
  return {
    files: [file(named(files[0]!.name, "merged", "pdf"), bytes, "pdf")],
    report: [
      { label: "Documents", value: String(files.length) },
      { label: "Pages", value: String(out.getPageCount()) },
      ...(fields ? [{ label: "Form fields", value: String(fields) }] : []),
      ...encryptionNote(...sources),
    ],
  };
};

export const split: ToolRun = async ([f], options, { progress, signal }) => {
  const src = await openPdf(f!, options.password);
  const count = src.getPageCount();
  const mode = String(options.mode ?? "ranges");
  let parts: { indices: number[]; label: string }[];

  if (mode === "each") parts = range(0, count - 1).map((i) => ({ indices: [i], label: `page-${i + 1}` }));
  else if (mode === "every") {
    const n = Math.max(1, Math.floor(num(options.every, 2)));
    parts = [];
    for (let s = 0; s < count; s += n) {
      const idx = range(s, Math.min(count, s + n) - 1);
      parts.push({ indices: idx, label: `pages-${describePages(idx)}` });
    }
  } else if (mode === "bookmarks") {
    const marks = readOutline(src)
      .filter((m) => m.pageIndex >= 0)
      .sort((a, b) => a.pageIndex - b.pageIndex);
    if (!marks.length) throw invalid("This PDF has no bookmarks to split by. Choose page ranges instead.");
    parts = [];
    // Pages before the first bookmark become their own part.
    if (marks[0]!.pageIndex > 0) parts.push({ indices: range(0, marks[0]!.pageIndex - 1), label: "front-matter" });
    marks.forEach((m, i) => {
      const end = i + 1 < marks.length ? marks[i + 1]!.pageIndex - 1 : count - 1;
      if (end >= m.pageIndex) parts.push({ indices: range(m.pageIndex, end), label: sanitize(m.title).slice(0, 60) || `part-${i + 1}` });
    });
  } else {
    parts = parseRangeGroups(options.ranges, count).map((idx) => ({ indices: idx, label: `pages-${describePages(idx)}` }));
  }

  const outputs = [];
  for (const [i, part] of parts.entries()) {
    throwIfAborted(signal);
    progress({ value: i / parts.length, label: `Writing part ${i + 1} of ${parts.length}` });
    const doc = await subset(src, part.indices);
    outputs.push(file(`${String(i + 1).padStart(String(parts.length).length, "0")}-${stem(f!.name)}-${part.label}.pdf`, await savePdf(doc), "pdf"));
  }
  return {
    files: bundle(outputs, named(f!.name, "split", "zip")),
    report: [{ label: "Parts", value: String(parts.length) }, ...encryptionNote(src)],
  };
};

export const removePages: ToolRun = async ([f], options) => {
  const src = await openPdf(f!, options.password);
  const count = src.getPageCount();
  const remove = new Set(parsePageList(options.pages, count, { allowEmpty: false }));
  const keep = range(0, count - 1).filter((i) => !remove.has(i));
  if (!keep.length) throw invalid("That would remove every page. Leave at least one.");
  const out = await subset(src, keep);
  return {
    files: [file(named(f!.name, "trimmed", "pdf"), await savePdf(out), "pdf")],
    report: [
      { label: "Removed", value: `${remove.size} page${remove.size === 1 ? "" : "s"} (${describePages([...remove])})` },
      { label: "Remaining", value: String(keep.length) },
      ...encryptionNote(src),
    ],
  };
};

export const extractPages: ToolRun = async ([f], options) => {
  const src = await openPdf(f!, options.password);
  const indices = parsePageList(options.pages, src.getPageCount());
  const out = await subset(src, indices);
  return {
    files: [file(named(f!.name, "extract", "pdf"), await savePdf(out), "pdf")],
    report: [{ label: "Pages", value: `${indices.length} (${describePages(indices)})` }, ...encryptionNote(src)],
  };
};

export const rotate: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  const angle = num(options.angle, 90);
  if (![90, 180, 270, -90].includes(angle)) throw invalid("Rotation must be 90, 180 or 270 degrees.");
  const indices = parsePageList(options.pages, doc.getPageCount(), { unique: true });
  for (const i of indices) {
    const page = doc.getPage(i);
    page.setRotation(degrees((((page.getRotation().angle + angle) % 360) + 360) % 360));
  }
  return {
    files: [file(named(f!.name, "rotated", "pdf"), await savePdf(doc), "pdf")],
    report: [{ label: "Rotated", value: `${indices.length} page${indices.length === 1 ? "" : "s"} by ${angle}°` }, ...encryptionNote(doc)],
  };
};

/** Sets crop boxes. Margins are percentages of each page's visible size. */
export const crop: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  const indices = parsePageList(options.pages, doc.getPageCount(), { unique: true });
  const pct = (k: string) => Math.min(98, Math.max(0, num(options[k], 0))) / 100;
  for (const i of indices) {
    const page = doc.getPage(i);
    const box = page.getCropBox();
    const frac = { x: pct("left"), y: pct("top"), w: 1 - pct("left") - pct("right"), h: 1 - pct("top") - pct("bottom") };
    if (frac.w <= 0.02 || frac.h <= 0.02) throw invalid("The crop leaves almost nothing of the page.");
    const rect = visualToUser(page, box, frac);
    page.setCropBox(rect.x, rect.y, rect.w, rect.h);
    // Keep the trim and art boxes inside the new crop box.
    page.node.delete(PDFName.of("TrimBox"));
    page.node.delete(PDFName.of("ArtBox"));
  }
  return {
    files: [file(named(f!.name, "cropped", "pdf"), await savePdf(doc), "pdf")],
    report: [{ label: "Cropped", value: `${indices.length} page${indices.length === 1 ? "" : "s"}` }, ...encryptionNote(doc)],
  };
};

/** Converts a top-left fractional rectangle on the displayed page to PDF user space. */
function visualToUser(page: PDFPage, box: { x: number; y: number; width: number; height: number }, f: { x: number; y: number; w: number; h: number }) {
  const rot = ((page.getRotation().angle % 360) + 360) % 360;
  // Map the rectangle back through the page rotation.
  let r = f;
  if (rot === 90) r = { x: f.y, y: 1 - f.x - f.w, w: f.h, h: f.w };
  else if (rot === 180) r = { x: 1 - f.x - f.w, y: 1 - f.y - f.h, w: f.w, h: f.h };
  else if (rot === 270) r = { x: 1 - f.y - f.h, y: f.x, w: f.h, h: f.w };
  return {
    x: box.x + r.x * box.width,
    y: box.y + (1 - r.y - r.h) * box.height,
    w: r.w * box.width,
    h: r.h * box.height,
  };
}

/** Draws an embedded page centred and scaled into a cell, honouring its rotation. */
function place(sheet: PDFPage, embedded: PDFEmbeddedPage, rotation: number, cell: { x: number; y: number; w: number; h: number }, flip = false) {
  const rot = ((rotation % 360) + 360) % 360;
  const quarter = rot === 90 || rot === 270;
  const pw = quarter ? embedded.height : embedded.width;
  const ph = quarter ? embedded.width : embedded.height;
  const s = Math.min(cell.w / pw, cell.h / ph);
  const w = pw * s;
  const h = ph * s;
  const cx = cell.x + (cell.w - w) / 2;
  const cy = cell.y + (cell.h - h) / 2;
  const total = (rot + (flip ? 180 : 0)) % 360;
  // drawPage turns counter-clockwise around the lower-left corner, and a
  // page's /Rotate is clockwise, so we turn by -total and move the anchor to
  // the corner the content swings away from.
  const pos =
    total === 0 ? { x: cx, y: cy } : total === 90 ? { x: cx, y: cy + h } : total === 180 ? { x: cx + w, y: cy + h } : { x: cx + w, y: cy };
  sheet.drawPage(embedded, { x: pos.x, y: pos.y, xScale: s, yScale: s, rotate: degrees(-total) });
}

const GRIDS: Record<number, [number, number]> = { 2: [1, 2], 4: [2, 2], 6: [2, 3], 9: [3, 3], 16: [4, 4] };

export const nUp: ToolRun = async ([f], options, { progress, signal }) => {
  const src = await openPdf(f!, options.password);
  const per = num(options.perSheet, 2);
  const grid = GRIDS[per];
  if (!grid) throw invalid("Choose 2, 4, 6, 9 or 16 pages per sheet.");
  let [sw, sh] = paperSize(options.paper, "A4P");
  let [cols, rows] = grid;
  // 2-up and 6-up read better side by side on a landscape sheet.
  if ((per === 2 || per === 6) && sh > sw) [sw, sh] = [sh, sw];
  if (sw < sh && cols > rows) [cols, rows] = [rows, cols];
  if (sw > sh && rows > cols) [cols, rows] = [rows, cols];
  const gutter = Math.max(0, num(options.margin, 10));
  const indices = parsePageList(options.pages, src.getPageCount());
  const out = await PDFDocument.create();
  const embedded = await out.embedPages(indices.map((i) => src.getPage(i)));
  const cw = (sw - gutter * (cols + 1)) / cols;
  const ch = (sh - gutter * (rows + 1)) / rows;
  for (let s = 0; s < embedded.length; s += per) {
    throwIfAborted(signal);
    progress({ value: s / embedded.length, label: "Imposing sheets" });
    const sheet = out.addPage([sw, sh]);
    for (let k = 0; k < per && s + k < embedded.length; k++) {
      const col = k % cols;
      const row = Math.floor(k / cols);
      const cell = { x: gutter + col * (cw + gutter), y: sh - gutter - (row + 1) * ch - row * gutter, w: cw, h: ch };
      place(sheet, embedded[s + k]!, src.getPage(indices[s + k]!).getRotation().angle, cell);
      if (options.border) sheet.drawRectangle({ x: cell.x, y: cell.y, width: cell.w, height: cell.h, borderColor: rgb(0.6, 0.6, 0.6), borderWidth: 0.5 });
    }
  }
  return {
    files: [file(named(f!.name, `${per}-up`, "pdf"), await savePdf(out), "pdf")],
    report: [{ label: "Sheets", value: `${indices.length} pages → ${out.getPageCount()} sheets` }, ...encryptionNote(src)],
  };
};

/** Saddle-stitch order for n pages (n divisible by 4): [front-left, front-right, back-left, back-right] per sheet. */
export function bookletOrder(n: number): number[][] {
  const sheets: number[][] = [];
  for (let i = 0; i < n / 4; i++) {
    sheets.push([n - 1 - 2 * i, 2 * i, 2 * i + 1, n - 2 - 2 * i]);
  }
  return sheets;
}

export const booklet: ToolRun = async ([f], options) => {
  const src = await openPdf(f!, options.password);
  const count = src.getPageCount();
  const padded = Math.ceil(count / 4) * 4;
  let [sw, sh] = paperSize(options.paper, "A4L");
  if (sh > sw) [sw, sh] = [sh, sw];
  const gutter = Math.max(0, num(options.margin, 0));
  const out = await PDFDocument.create();
  const embedded = await out.embedPages(src.getPages());
  const half = (sw - gutter) / 2;
  const shortEdge = options.binding === "short";
  for (const [a, b, c, d] of bookletOrder(padded)) {
    for (const [side, [left, right]] of [
      [0, [a, b]],
      [1, [c, d]],
    ] as const) {
      const sheet = out.addPage([sw, sh]);
      const flip = shortEdge && side === 1;
      const slots = flip ? [right, left] : [left, right];
      slots.forEach((idx, k) => {
        if (idx! >= count) return;
        place(sheet, embedded[idx!]!, src.getPage(idx!).getRotation().angle, { x: k * (half + gutter), y: 0, w: half, h: sh }, flip);
      });
      if (options.guides) {
        sheet.drawLine({ start: { x: sw / 2, y: 0 }, end: { x: sw / 2, y: 14 }, thickness: 0.5, color: rgb(0.5, 0.5, 0.5) });
        sheet.drawLine({ start: { x: sw / 2, y: sh - 14 }, end: { x: sw / 2, y: sh }, thickness: 0.5, color: rgb(0.5, 0.5, 0.5) });
      }
    }
  }
  out.catalog.set(PDFName.of("ViewerPreferences"), out.context.obj({ Duplex: shortEdge ? "DuplexFlipShortEdge" : "DuplexFlipLongEdge", NumCopies: PDFNumber.of(1) }));
  return {
    files: [file(named(f!.name, "booklet", "pdf"), await savePdf(out), "pdf")],
    report: [
      { label: "Sheets", value: `${padded / 4} (print double-sided, ${shortEdge ? "short" : "long"} edge)` },
      ...(padded > count ? [{ label: "Blank pages added", value: String(padded - count) }] : []),
      ...encryptionNote(src),
    ],
  };
};
