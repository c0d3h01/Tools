import { PDFArray, PDFDict, PDFDocument, PDFHexString, PDFName, type PDFObject, PDFRawStream, PDFRef, PDFStream, PDFString, StandardFontEmbedder, StandardFonts, TextRenderingMode, decodePDFRawStream, beginText, endText, setFontAndSize, setTextMatrix, setTextRenderingMode, showText, type PDFPage } from "@cantoo/pdf-lib";
import { ToolError, invalid, throwIfAborted } from "../errors";
import { FontBook } from "../fonts";
import { Flow, heading, para, type Block } from "../layout/flow";
import { inDisplaySpace } from "../pdf/geometry";
import { encryptionNote, openPdf, savePdf } from "../pdf/open";
import { canvasBytes, openDrawing, type PdfDrawing } from "../pdf/draw";
import { openReader, type TextReader } from "../pdf/ocr";
import { openPdfjs, pageText, type PageText } from "../pdf/pdfjs";
import { paperSize } from "../pdf/paper";
import { pagePlainText } from "../text/structure";
import { file, named, textFile } from "../util/files";
import { parsePageList, range } from "../util/pages";
import { collectGarbage } from "../pdf/images";
import { rasterize } from "./raster";
import type { ToolRun } from "../types";

/* ------------------------------------------------------------------ OCR */

interface PlacedWord {
  text: string;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  baseline: number;
}

/** Writes recognised words as invisible text positioned over the page image. */
async function addInvisibleText(page: PDFPage, fonts: FontBook, words: PlacedWord[], scale: number) {
  await inDisplaySpace(page, async ({ height }) => {
    for (const w of words) {
      const text = w.text.trim();
      if (!text) continue;
      const width = (w.x1 - w.x0) / scale;
      const size = Math.max(2, ((w.y1 - w.y0) / scale) * 0.92);
      const x = w.x0 / scale;
      const y = height - w.baseline / scale;
      const segments = await fonts.segments(text, "sans");
      const natural = segments.reduce((s, g) => s + g.font.widthOfTextAtSize(g.text, size), 0) || 1;
      const squeeze = width / natural;
      let cx = x;
      for (const seg of segments) {
        const key = page.node.newFontDictionary(seg.font.name, seg.font.ref);
        page.pushOperators(
          beginText(),
          setTextRenderingMode(TextRenderingMode.Invisible),
          setFontAndSize(key, size),
          setTextMatrix(squeeze, 0, 0, 1, cx, y),
          showText(seg.font.encodeText(seg.text)),
          endText(),
        );
        cx += seg.font.widthOfTextAtSize(seg.text, size) * squeeze;
      }
    }
  });
}

export const ocr: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  const { doc: pdf, close } = await openPdfjs(f!, options.password);
  const lang = String(options.language || "eng");
  const dpi = Number(options.dpi) || 300;
  const wanted = parsePageList(options.pages, doc.getPageCount());
  const pages = wanted.length ? wanted : range(0, doc.getPageCount() - 1);
  const fonts = new FontBook(doc);
  const texts: string[] = [];
  let skipped = 0;
  let recognised = 0;
  let reader: TextReader | null = null;
  let drawing: PdfDrawing | null = null;
  try {
    for (const [n, i] of pages.entries()) {
      throwIfAborted(ctx.signal);
      const page = await pdf.getPage(i + 1);
      const existing = await pageText(page);
      if (options.skipText !== false && existing.runs.reduce((s, r) => s + r.text.trim().length, 0) > 20) {
        skipped++;
        texts.push(pagePlainText(existing));
        page.cleanup();
        continue;
      }
      page.cleanup();
      if (!reader) {
        ctx.progress({ value: n / pages.length, label: "Loading OCR engine and language data" });
        reader = await openReader(lang, ctx.signal);
      }
      drawing ??= await openDrawing(f!, options.password, { annotations: false });
      ctx.progress({ value: n / pages.length, label: `Recognising page ${i + 1}` });
      const image = await drawing.pixels(i, dpi);
      const result = await reader.read(image);
      const words: PlacedWord[] = [];
      for (const line of result.blocks.flatMap((b) => b.paragraphs.flatMap((p) => p.lines)))
        for (const w of line.words) {
          const b = w.bbox;
          // The baseline's height under the middle of the word.
          const { x0, y0, x1, y1 } = line.baseline;
          const t = x1 > x0 ? ((b.x0 + b.x1) / 2 - x0) / (x1 - x0) : 0;
          const base = y0 + (y1 - y0) * t;
          words.push({ text: w.text, ...b, baseline: Math.min(b.y1, Math.max(b.y0, base)) });
        }
      await addInvisibleText(doc.getPage(i), fonts, words, image.scale);
      texts.push(result.text.trim());
      recognised++;
    }
  } finally {
    drawing?.close();
    reader?.close();
    await close();
  }
  const files = [file(named(f!.name, "ocr", "pdf"), await savePdf(doc), "pdf")];
  if (options.alsoText) files.push(textFile(named(f!.name, "ocr", "txt"), texts.map((t, k) => `--- Page ${pages[k]! + 1} ---\n${t}`).join("\n\n")));
  return {
    files,
    report: [
      { label: "Pages recognised", value: String(recognised), tone: recognised ? "good" : "neutral" },
      ...(skipped ? [{ label: "Already had text", value: String(skipped) }] : []),
      { label: "Language", value: lang },
      ...encryptionNote(doc),
    ],
  };
};

/* --------------------------------------------------------------- redact */

const PATTERNS: Record<string, RegExp> = {
  email: /[\w.+-]+@[\w-]+(\.[\w-]+)+/g,
  phone: /(?<!\w)(\+?\d[\d ().-]{7,}\d)(?!\w)/g,
  card: /(?<!\d)(?:\d[ -]?){13,19}(?!\d)/g,
  iban: /\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,4})?\b/g,
};

function luhn(digits: string): boolean {
  let sum = 0;
  let alt = false;
  for (let i = digits.length - 1; i >= 0; i--) {
    let n = Number(digits[i]);
    if (alt) n = n * 2 > 9 ? n * 2 - 9 : n * 2;
    sum += n;
    alt = !alt;
  }
  return digits.length >= 13 && sum % 10 === 0;
}

interface RedactionBox {
  page: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Match {
  page: number;
  kind: string;
  text: string;
  boxes: RedactionBox[];
}

/* Relative advance widths for placing character boxes inside a run. pdf.js
 * gives one width per run; spreading it evenly makes wide letters (W, M)
 * stick out of their box, so widths come from Helvetica's metrics instead. */
const metrics = StandardFontEmbedder.for(StandardFonts.Helvetica as never);
const widthCache = new Map<string, number>();
function advance(ch: string): number {
  let w = widthCache.get(ch);
  if (w === undefined) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp >= 0x2e80) w = 1000; // CJK and other full-width scripts
    else {
      try {
        w = metrics.widthOfTextAtSize(ch, 1000);
      } catch {
        w = 0;
      }
      if (!(w > 0)) w = ch.trim() ? 556 : 278;
    }
    widthCache.set(ch, w);
  }
  return w;
}

/** Runs grouped into lines (tolerating baseline jitter), each sorted left to right. */
function textLines(page: PageText): PageText["runs"][] {
  const runs = page.runs.filter((r) => r.text.length).sort((a, b) => a.y - b.y || a.x - b.x);
  const lines: { y: number; size: number; runs: PageText["runs"] }[] = [];
  for (const r of runs) {
    const line = lines.find((l) => Math.abs(l.y - r.y) < Math.max(1.5, Math.min(l.size, r.size) * 0.45));
    if (line) line.runs.push(r);
    else lines.push({ y: r.y, size: r.size, runs: [r] });
  }
  return lines.map((l) => l.runs.sort((a, b) => a.x - b.x));
}

/**
 * Finds terms and patterns in positioned text. Boxes are in display points, top-left origin.
 * A space is inserted between runs only where there is a visible gap, so a word that the PDF
 * stores in pieces (kerning, font switches) is still found as one word.
 */
export function findMatches(page: PageText, pageIndex: number, terms: string[], patterns: string[]): Match[] {
  const chars: { box: RedactionBox | null }[] = [];
  let str = "";
  const push = (ch: string, box: RedactionBox | null) => {
    str += ch;
    chars.push({ box });
  };
  for (const line of textLines(page)) {
    if (str) push("\n", null);
    let end = -Infinity;
    for (const r of line) {
      const glyphs = [...r.text];
      const gap = r.x - end;
      if (Number.isFinite(end) && gap > r.size * 0.15 && !str.endsWith(" ") && !/^\s/.test(r.text)) push(" ", null);
      const weights = glyphs.map(advance);
      const total = weights.reduce((a, b) => a + b, 0) || 1;
      let x = r.x;
      for (const [k, ch] of glyphs.entries()) {
        const w = (weights[k]! / total) * r.w;
        push(ch, { page: pageIndex, x, y: r.y - r.size * 0.92, w, h: r.size * 1.18 });
        x += w;
      }
      end = Math.max(end, r.x + r.w);
    }
  }
  const out: Match[] = [];
  const collect = (re: RegExp, kind: string, check?: (s: string) => boolean) => {
    for (const m of str.matchAll(re)) {
      const value = m[0];
      if (!value || (check && !check(value))) continue;
      const start = [...str.slice(0, m.index)].length;
      const len = [...value].length;
      const boxes = mergeBoxes(chars.slice(start, start + len).flatMap((c) => (c.box ? [c.box] : [])));
      if (boxes.length) out.push({ page: pageIndex, kind, text: value, boxes });
    }
  };
  for (const t of terms) {
    const escaped = t.trim().replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/\s+/g, "\\s+");
    if (escaped) collect(new RegExp(escaped, "giu"), "term");
  }
  for (const p of patterns) {
    const re = PATTERNS[p];
    if (re) collect(new RegExp(re.source, re.flags), p, p === "card" ? (s) => luhn(s.replace(/\D/g, "")) : undefined);
  }
  return out;
}

/** Merges per-character boxes into one box per line. */
function mergeBoxes(boxes: RedactionBox[]): RedactionBox[] {
  const out: RedactionBox[] = [];
  for (const b of boxes) {
    const last = out.at(-1);
    if (last && Math.abs(last.y - b.y) < b.h * 0.5) {
      const right = Math.max(last.x + last.w, b.x + b.w);
      last.x = Math.min(last.x, b.x);
      last.w = right - last.x;
      last.h = Math.max(last.h, b.h);
    } else out.push({ ...b });
  }
  return out;
}

/* Every text string the document holds outside page content: Info fields,
 * bookmark titles, annotation and form values, structure alt text. */
function eachString(doc: PDFDocument, visit: (value: string, replace: (next: string) => void, owner: PDFDict | PDFArray) => void) {
  const seen = new Set<PDFObject>();
  const walk = (o: PDFObject | undefined) => {
    if (!o || seen.has(o)) return;
    seen.add(o);
    if (o instanceof PDFStream) return walk(o.dict);
    if (o instanceof PDFDict) {
      for (const [k, v] of o.entries()) {
        if (v instanceof PDFString || v instanceof PDFHexString) visit(v.decodeText(), (next) => o.set(k, PDFHexString.fromText(next)), o);
        else walk(v);
      }
    } else if (o instanceof PDFArray) {
      o.asArray().forEach((v, i) => {
        if (v instanceof PDFString || v instanceof PDFHexString) visit(v.decodeText(), (next) => o.set(i, PDFHexString.fromText(next)), o);
        else walk(v);
      });
    }
  };
  for (const [, obj] of doc.context.enumerateIndirectObjects()) walk(obj);
  const info = doc.context.trailerInfo.Info;
  if (info && !(info instanceof PDFRef)) walk(info as PDFObject);
}

/** Text of metadata and attachment streams, where a redacted value can hide outside the pages. */
function hiddenStreams(doc: PDFDocument): { ref: PDFRef; text: string; type: string }[] {
  const out = [];
  for (const [ref, obj] of doc.context.enumerateIndirectObjects()) {
    if (!(obj instanceof PDFRawStream)) continue;
    const type = obj.dict.get(PDFName.of("Type"))?.toString() ?? "";
    if (type !== "/Metadata" && type !== "/EmbeddedFile") continue;
    let bytes: Uint8Array;
    try {
      bytes = decodePDFRawStream(obj).decode();
    } catch {
      bytes = obj.contents;
    }
    out.push({ ref, type, text: new TextDecoder("utf-8", { fatal: false }).decode(bytes) });
  }
  return out;
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/\s+/g, "\\s+");

/** Removes the redacted values from everything outside page content. Returns what was cleaned. */
function scrubDocument(doc: PDFDocument, needles: string[], keepPages: Set<number>) {
  const re = needles.length ? new RegExp(needles.map(escapeRe).join("|"), "giu") : null;
  const hit = (s: string) => Boolean(re) && new RegExp(re!.source, "iu").test(s);
  let strings = 0;
  let annots = 0;
  if (!re) return { strings, annots, streams: 0 };
  // Annotations that mention a value lose more than their text: their appearance shows it too.
  doc.getPages().forEach((page, i) => {
    if (!keepPages.has(i)) return;
    const list = page.node.Annots();
    if (!list) return;
    const kept = [];
    for (let k = 0; k < list.size(); k++) {
      const ref = list.get(k);
      const a = doc.context.lookup(ref);
      let mentions = false;
      if (a instanceof PDFDict) {
        for (const [key, v] of a.entries()) {
          if (key.toString() === "/P" || key.toString() === "/Parent") continue;
          const s = v instanceof PDFString || v instanceof PDFHexString ? v.decodeText() : "";
          if (s && hit(s)) mentions = true;
        }
      }
      if (mentions) annots++;
      else kept.push(ref);
    }
    page.node.set(PDFName.of("Annots"), doc.context.obj(kept));
  });
  eachString(doc, (value, replace) => {
    if (!hit(value)) return;
    replace(value.replace(new RegExp(re.source, "giu"), "[redacted]"));
    strings++;
  });
  let streams = 0;
  for (const s of hiddenStreams(doc)) {
    if (!hit(s.text)) continue;
    streams++;
    if (s.type === "/Metadata") doc.context.assign(s.ref, doc.context.flateStream("", { Type: "Metadata", Subtype: "XML" }));
    else doc.context.assign(s.ref, doc.context.flateStream("[redacted]", { Type: "EmbeddedFile" }));
  }
  if (doc.catalog.get(PDFName.of("Metadata")) && streams) doc.catalog.delete(PDFName.of("Metadata"));
  return { strings, annots, streams };
}

/** An area drawn on a page, as fractions of the displayed page from its top-left corner. */
interface DrawnArea {
  page: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

function drawnAreas(input: unknown, pages: number): DrawnArea[] {
  if (!Array.isArray(input)) return [];
  return (input as DrawnArea[]).map((a) => {
    const ok = Number.isInteger(a?.page) && a.page >= 0 && a.page < pages && [a.x, a.y, a.width, a.height].every(Number.isFinite) && a.width > 0 && a.height > 0;
    // Skipping a bad area would leave something visible that the person meant to hide.
    if (!ok) throw invalid("One of the areas doesn't fit this document. Remove the areas and draw them again.");
    return a;
  });
}

/**
 * Text under a drawn area isn't known, so nothing can be searched for by
 * value. Instead this drops every other place a page's text is kept: the
 * values of form fields on these pages, the form's XML copy and the
 * document's structure tree, which can repeat text for screen readers.
 */
function dropPageCopies(doc: PDFDocument, pages: Iterable<number>) {
  const clear = ["V", "DV", "RV", "AP", "TU", "MK", "Contents", "RC", "Opt", "I"].map((k) => PDFName.of(k));
  for (const i of pages) {
    const annots = doc.getPage(i).node.Annots();
    for (let k = 0; annots && k < annots.size(); k++) {
      let node = doc.context.lookup(annots.get(k));
      for (let depth = 0; node instanceof PDFDict && depth < 32; depth++) {
        for (const key of clear) node.delete(key);
        node = doc.context.lookup(node.get(PDFName.of("Parent")));
      }
    }
  }
  const form = doc.context.lookup(doc.catalog.get(PDFName.of("AcroForm")));
  if (form instanceof PDFDict) form.delete(PDFName.of("XFA"));
  doc.catalog.delete(PDFName.of("StructTreeRoot"));
  doc.catalog.delete(PDFName.of("MarkInfo"));
}

/** Re-reads a redacted file and lists every place a redacted value still appears. */
async function findLeaks(bytes: Uint8Array, password: unknown, terms: string[], patterns: string[], values: string[]): Promise<string[]> {
  const leaks: string[] = [];
  const { doc: pdf, close } = await openPdfjs(bytes, password);
  try {
    for (let i = 0; i < pdf.numPages; i++) {
      const page = await pdf.getPage(i + 1);
      const found = findMatches(await pageText(page), i, terms, patterns);
      page.cleanup();
      if (found.length) leaks.push(`page ${i + 1} text`);
    }
  } finally {
    await close();
  }
  const doc = await PDFDocument.load(bytes, { ignoreEncryption: true, updateMetadata: false, throwOnInvalidObject: false });
  const needles = values.map((v) => v.toLowerCase().replace(/\s+/g, " ")).filter(Boolean);
  const contains = (s: string) => {
    const t = s.toLowerCase().replace(/\s+/g, " ");
    return needles.some((n) => t.includes(n));
  };
  let inStrings = false;
  eachString(doc, (value) => {
    if (contains(value)) inStrings = true;
  });
  if (inStrings) leaks.push("document strings (metadata, bookmarks, notes or form values)");
  for (const s of hiddenStreams(doc)) if (contains(s.text)) leaks.push(s.type === "/Metadata" ? "XMP metadata" : "an attached file");
  return leaks;
}

export const redact: ToolRun = async ([f], options, ctx) => {
  const terms = String(options.terms ?? "")
    .split(/\n/)
    .map((t) => t.trim())
    .filter(Boolean);
  const patterns = Array.isArray(options.patterns) ? (options.patterns as string[]) : [];
  const doc = await openPdf(f!, options.password);
  const drawn = drawnAreas(options.areas, doc.getPageCount());
  if (!terms.length && !patterns.length && !drawn.length) throw invalid("Draw over what you want to hide, enter words to find, or pick a pattern.");
  const { doc: pdf, close } = await openPdfjs(f!, options.password);
  const byPage = new Map<number, RedactionBox[]>();
  const matches: Match[] = [];
  try {
    for (let i = 0; i < pdf.numPages; i++) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: (i / pdf.numPages) * 0.3, label: `Searching page ${i + 1}` });
      const page = await pdf.getPage(i + 1);
      const text = await pageText(page);
      page.cleanup();
      const found = findMatches(text, i, terms, patterns);
      matches.push(...found);
      const boxes = found.flatMap((m) => m.boxes);
      if (boxes.length) byPage.set(i, boxes);
    }
  } finally {
    await close();
  }
  // Values to hunt for outside the pages: the terms, plus the actual text each pattern matched.
  const values = [...new Set([...terms, ...matches.filter((m) => m.kind !== "term").map((m) => m.text)])];
  for (const a of drawn) if (!byPage.has(a.page)) byPage.set(a.page, []);
  if (!byPage.size && !values.length) throw new ToolError("empty", "Nothing matched, so nothing was redacted. Check spelling, or note that scanned pages need OCR first.");
  const dpi = Number(options.dpi) || 200;
  const pad = 1.5;
  if (drawn.length) dropPageCopies(doc, new Set(drawn.map((a) => a.page)));
  const rebuilt = [...byPage.keys()].sort((a, b) => a - b);
  await rasterize(doc, f!.bytes, options.password, rebuilt, dpi, ctx, (i) => (g, scale) => {
    g.fillStyle = "#000";
    for (const b of byPage.get(i) ?? []) g.fillRect((b.x - pad) * scale, (b.y - pad) * scale, (b.w + pad * 2) * scale, (b.h + pad * 2) * scale);
    for (const a of drawn) {
      if (a.page !== i) continue;
      // Rounded outward, so no edge of what is underneath shows through.
      const { width, height } = g.canvas;
      const x = Math.floor(a.x * width);
      const y = Math.floor(a.y * height);
      g.fillRect(x, y, Math.ceil((a.x + a.width) * width) - x, Math.ceil((a.y + a.height) * height) - y);
    }
  });
  ctx.progress({ value: 0.9, label: "Removing hidden copies" });
  const untouched = new Set(doc.getPageIndices().filter((i) => !byPage.has(i)));
  const scrubbed = scrubDocument(doc, values, untouched);
  // Drop the old page content, fonts and anything else nothing points to any more.
  collectGarbage(doc);
  if (!byPage.size && !scrubbed.strings && !scrubbed.annots && !scrubbed.streams) {
    throw new ToolError("empty", "Nothing matched, so nothing was redacted. Check spelling, or note that scanned pages need OCR first.");
  }
  const bytes = await savePdf(doc);
  ctx.progress({ value: 0.95, label: "Verifying" });
  const leaks = await findLeaks(bytes, undefined, terms, patterns, values);
  if (leaks.length) {
    throw new ToolError("unsupported", `Redaction stopped: the result still contained a redacted value in ${leaks.join(", ")}. No file was produced, so nothing leaked.`);
  }
  const report = {
    tool: "tools.redact",
    document: f!.name,
    redactedAt: new Date().toISOString(),
    pages: rebuilt.map((p) => p + 1),
    matches: matches.map((m) => ({ page: m.page + 1, kind: m.kind, length: m.text.length, preview: m.text.length > 4 ? `${m.text.slice(0, 2)}…${m.text.slice(-1)}` : "…" })),
    drawnAreas: drawn.map((a) => ({ page: a.page + 1, x: a.x, y: a.y, width: a.width, height: a.height })),
    outsidePages: scrubbed,
    verified: true,
  };
  const elsewhere = scrubbed.strings + scrubbed.annots + scrubbed.streams;
  return {
    files: [file(named(f!.name, "redacted", "pdf"), bytes, "pdf"), textFile(named(f!.name, "redaction-report", "json"), JSON.stringify(report, null, 2), "json")],
    report: [
      ...(terms.length || patterns.length ? [{ label: "Matches", value: String(matches.length) }] : []),
      ...(drawn.length ? [{ label: "Areas drawn", value: String(drawn.length) }] : []),
      { label: "Pages rebuilt as images", value: report.pages.join(", ") || "None" },
      ...(elsewhere ? [{ label: "Removed outside the pages", value: `${elsewhere} (metadata, bookmarks, notes or attachments)` }] : []),
      { label: "Other pages", value: "Unchanged, text still selectable" },
      ...(values.length ? [{ label: "Verified", value: "Output re-read: no redacted value remains", tone: "good" as const }] : []),
      ...(drawn.length ? [{ label: "Check", value: "Bookmarks, notes and other pages may repeat what you covered. Add those words to find them too.", tone: "warn" as const }] : []),
    ],
    data: report,
  };
};

/* -------------------------------------------------------------- compare */

/** Word-level diff (LCS) returning removed and added word runs. */
export function diffWords(a: string[], b: string[]): { op: "same" | "add" | "del"; words: string[] }[] {
  const n = a.length;
  const m = b.length;
  if (n * m > 4_000_000) {
    // Too large for a full table: report whole-page replacement.
    return [{ op: "del", words: a }, { op: "add", words: b }];
  }
  const dp = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) dp[i]![j] = a[i] === b[j] ? dp[i + 1]![j + 1]! + 1 : Math.max(dp[i + 1]![j]!, dp[i]![j + 1]!);
  const out: { op: "same" | "add" | "del"; words: string[] }[] = [];
  const push = (op: "same" | "add" | "del", w: string) => {
    const last = out.at(-1);
    if (last?.op === op) last.words.push(w);
    else out.push({ op, words: [w] });
  };
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) push("same", a[i++]!), j++;
    else if (dp[i + 1]![j]! >= dp[i]![j + 1]!) push("del", a[i++]!);
    else push("add", b[j++]!);
  }
  while (i < n) push("del", a[i++]!);
  while (j < m) push("add", b[j++]!);
  return out;
}

export const compare: ToolRun = async (files, options, ctx) => {
  if (files.length !== 2) throw invalid("Choose exactly two PDFs: the original first, then the revised version.");
  const [fa, fb] = files as [typeof files[0], typeof files[0]];
  const A = await openPdfjs(fa!, options.password);
  const B = await openPdfjs(fb!, options.password);
  const drawA = await openDrawing(fa!, options.password);
  const drawB = await openDrawing(fb!, options.password);
  const dpi = Number(options.dpi) || 110;
  const out = await PDFDocument.create();
  const flow = new Flow(out, { size: paperSize("a4"), margin: 48 });
  const pages = Math.max(A.doc.numPages, B.doc.numPages);
  const summary: { page: number; pixels: number; added: string[]; removed: string[] }[] = [];
  try {
    for (let i = 0; i < pages; i++) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: i / pages, label: `Comparing page ${i + 1} of ${pages}` });
      const pa = i < A.doc.numPages ? await A.doc.getPage(i + 1) : null;
      const pb = i < B.doc.numPages ? await B.doc.getPage(i + 1) : null;
      const ra = pa ? await drawA.draw(i, dpi) : null;
      const rb = pb ? await drawB.draw(i, dpi) : null;
      const ta = pa ? (await pageText(pa)).runs.map((r) => r.text).join(" ").split(/\s+/).filter(Boolean) : [];
      const tb = pb ? (await pageText(pb)).runs.map((r) => r.text).join(" ").split(/\s+/).filter(Boolean) : [];
      const diff = diffWords(ta, tb);
      const added = diff.filter((d) => d.op === "add").map((d) => d.words.join(" "));
      const removed = diff.filter((d) => d.op === "del").map((d) => d.words.join(" "));
      const base = rb ?? ra!;
      const w = base.width;
      const h = base.height;
      const g = base.canvas.getContext("2d") as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
      let changed = 0;
      if (ra && rb) {
        const ga = ra.canvas.getContext("2d") as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
        const da = ga.getImageData(0, 0, Math.min(w, ra.width), Math.min(h, ra.height));
        const db = g.getImageData(0, 0, w, h);
        for (let y = 0; y < h; y++) {
          for (let x = 0; x < w; x++) {
            const k = (y * w + x) * 4;
            const inA = x < da.width && y < da.height;
            const ka = (y * da.width + x) * 4;
            const delta = inA ? Math.abs(db.data[k]! - da.data[ka]!) + Math.abs(db.data[k + 1]! - da.data[ka + 1]!) + Math.abs(db.data[k + 2]! - da.data[ka + 2]!) : 255;
            if (delta > 60) {
              changed++;
              db.data[k] = 236;
              db.data[k + 1] = 18;
              db.data[k + 2] = 120;
            } else {
              // Fade unchanged content so the differences stand out.
              db.data[k] = 255 - (255 - db.data[k]!) * 0.35;
              db.data[k + 1] = 255 - (255 - db.data[k + 1]!) * 0.35;
              db.data[k + 2] = 255 - (255 - db.data[k + 2]!) * 0.35;
            }
          }
        }
        g.putImageData(db, 0, 0);
      }
      pa?.cleanup();
      pb?.cleanup();
      const pct = ra && rb ? (changed / (w * h)) * 100 : 100;
      summary.push({ page: i + 1, pixels: Number(pct.toFixed(2)), added, removed });
      if (pct === 0 && !added.length && !removed.length) continue;
      const blocks: Block[] = [heading(`Page ${i + 1}${!pa ? " — only in revised" : !pb ? " — only in original" : ""}`, 2)];
      blocks.push(para(`${pct.toFixed(2)}% of pixels changed · ${added.length} insertion(s) · ${removed.length} deletion(s)`, { size: 9, color: [0.35, 0.38, 0.4], spaceAfter: 8 }));
      blocks.push({ kind: "image", bytes: await canvasBytes(base.canvas, "image/jpeg", 0.85), format: "jpg", width: flow.contentWidth, align: "center", spaceAfter: 10 });
      for (const r of removed.slice(0, 40)) blocks.push(para(`− ${r}`, { size: 9, color: [0.71, 0.14, 0.14], spaceAfter: 2 }));
      for (const a of added.slice(0, 40)) blocks.push(para(`+ ${a}`, { size: 9, color: [0.04, 0.42, 0.29], spaceAfter: 2 }));
      if (flow.pages.length) await flow.add({ kind: "pagebreak" });
      else await flow.newPage();
      await flow.addAll(blocks);
    }
  } finally {
    drawA.close();
    drawB.close();
    await A.close();
    await B.close();
  }
  const changedPages = summary.filter((s) => s.pixels > 0 || s.added.length || s.removed.length);
  // Cover page with the summary, followed by one page per changed page.
  const final = await PDFDocument.create();
  const cover = new Flow(final, { size: paperSize("a4"), margin: 56 });
  await cover.newPage();
  await cover.addAll([
    heading("Comparison report"),
    para(`Original: ${fa!.name} (${A.doc.numPages} pages)`, { size: 11, spaceAfter: 2 }),
    para(`Revised: ${fb!.name} (${B.doc.numPages} pages)`, { size: 11, spaceAfter: 12 }),
    para(
      changedPages.length
        ? `${changedPages.length} of ${pages} page(s) differ. Changed pixels are shown in magenta on the revised page; unchanged content is faded.`
        : "No visible or textual differences were found.",
      { size: 11 },
    ),
  ]);
  for (const p of await final.copyPages(out, out.getPageIndices())) final.addPage(p);
  return {
    files: [file(named(fb!.name, "comparison", "pdf"), await savePdf(final), "pdf")],
    report: [
      { label: "Pages compared", value: String(pages) },
      { label: "Pages with changes", value: String(changedPages.length), tone: changedPages.length ? "warn" : "good" },
    ],
    data: { original: fa!.name, revised: fb!.name, pages: summary },
  };
};

