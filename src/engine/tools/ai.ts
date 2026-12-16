import { PDFDocument } from "@cantoo/pdf-lib";
import { post, postJSON, sseTokens } from "../api";
import { ToolError, invalid, throwIfAborted } from "../errors";
import { Flow, heading, para, textBlocks, type Block } from "../layout/flow";
import { savePdf } from "../pdf/open";
import { paperSize } from "../pdf/paper";
import { allText, openPdfjs } from "../pdf/pdfjs";
import { structure, type Structured } from "../text/structure";
import { file, named, stem, textFile } from "../util/files";
import { parsePageList, range } from "../util/pages";
import type { InputFile, ToolOptions, ToolRun } from "../types";

/* ---------------------------------------------------------- text access */

interface DocText {
  pages: { page: number; text: string }[];
  blocks: Structured[];
}

async function documentText(f: InputFile, options: ToolOptions): Promise<DocText> {
  const { doc, close } = await openPdfjs(f, options.password);
  try {
    const wanted = parsePageList(options.pages, doc.numPages);
    const pages = wanted.length ? wanted : range(0, doc.numPages - 1);
    const texts = await allText(doc, pages);
    const blocks = structure(texts);
    const perPage: { page: number; text: string }[] = [];
    let current = { page: pages[0]! + 1, text: "" };
    let k = 0;
    for (const b of blocks) {
      if (b.kind === "pagebreak") {
        perPage.push(current);
        current = { page: pages[++k]! + 1, text: "" };
        continue;
      }
      const t = b.kind === "list" ? b.items.map((i) => `• ${i}`).join("\n") : b.text;
      current.text += `${t}\n\n`;
    }
    perPage.push(current);
    const total = perPage.reduce((s, p) => s + p.text.trim().length, 0);
    if (total < 20) throw new ToolError("empty", "This PDF has almost no text. If it is a scan, run OCR PDF first.");
    return { pages: perPage, blocks };
  } finally {
    await close();
  }
}

/* ------------------------------------------------- extractive summarizer */

const STOP = new Set(
  "a an and are as at be been but by for from has have he her his i in into is it its of on or our she so than that the their them there these they this to was we were which will with you your not can may also more most such other any all one two each".split(" "),
);

export function sentences(text: string): string[] {
  return text
    .replace(/\s+/g, " ")
    .split(/(?<=[.!?。！？])\s+(?=[A-Z0-9“"'(\p{Lu}\p{Lo}])/u)
    .map((s) => s.trim())
    .filter((s) => s.length > 25 && s.length < 600);
}

const tokens = (s: string) => (s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? []).filter((w) => w.length > 2 && !STOP.has(w));

/** Picks the most representative sentences, in document order. */
export function extractiveSummary(text: string, count: number): string[] {
  const list = sentences(text);
  if (list.length <= count) return list;
  const freq = new Map<string, number>();
  for (const s of list) for (const w of new Set(tokens(s))) freq.set(w, (freq.get(w) ?? 0) + 1);
  const max = Math.max(...freq.values());
  const scored = list.map((s, i) => {
    const ws = tokens(s);
    const score = ws.reduce((a, w) => a + (freq.get(w)! / max), 0) / Math.sqrt(ws.length || 1);
    const position = i < list.length * 0.1 ? 1.25 : 1;
    return { i, s, score: score * position };
  });
  // Greedy selection with redundancy penalty.
  const chosen: typeof scored = [];
  const overlap = (a: string, b: string) => {
    const A = new Set(tokens(a));
    const B = tokens(b);
    return B.filter((w) => A.has(w)).length / (B.length || 1);
  };
  for (const c of [...scored].sort((a, b) => b.score - a.score)) {
    if (chosen.length >= count) break;
    if (chosen.some((x) => overlap(x.s, c.s) > 0.6)) continue;
    chosen.push(c);
  }
  return chosen.sort((a, b) => a.i - b.i).map((c) => c.s);
}

const COUNTS = { short: 3, medium: 6, long: 12 } as const;

async function textToPdf(title: string, body: Block[]): Promise<Uint8Array> {
  const doc = await PDFDocument.create();
  const flow = new Flow(doc, { size: paperSize("a4"), margin: 64 });
  await flow.addAll([heading(title, 1), ...body]);
  doc.setTitle(title);
  return savePdf(doc);
}

export const summarize: ToolRun = async ([f], options, ctx) => {
  ctx.progress({ label: "Reading text" });
  const { pages } = await documentText(f!, options);
  const text = pages.map((p) => p.text).join("\n");
  const length = (["short", "medium", "long"].includes(String(options.length)) ? options.length : "medium") as keyof typeof COUNTS;
  const bullets = options.style === "bullets";
  let summary: string;
  let engine: string;
  const local = () => {
    const picked = extractiveSummary(text, COUNTS[length]);
    return bullets ? picked.map((s) => `- ${s}`).join("\n") : picked.join(" ");
  };
  if (options.engine === "local") {
    summary = local();
    engine = "On this device (extractive)";
  } else {
    ctx.progress({ label: "Asking Workers AI" });
    try {
      const res = await postJSON<{ summary: string }>("/ai/summarize", { text: text.slice(0, 48_000), length, style: options.style, language: options.language ?? "auto" }, ctx.signal);
      summary = res.summary.trim();
      engine = text.length > 48_000 ? "Workers AI (first 48,000 characters)" : "Workers AI";
    } catch (e) {
      if (e instanceof ToolError && e.code === "cancelled") throw e;
      summary = local();
      engine = `On this device — ${(e as Error).message}`;
    }
  }
  if (!summary) throw new ToolError("empty", "No summary could be produced from this text.");
  const title = `Summary · ${stem(f!.name)}`;
  return {
    files: [file(named(f!.name, "summary", "pdf"), await textToPdf(title, textBlocks(summary)), "pdf"), textFile(named(f!.name, "summary", "md"), `# ${title}\n\n${summary}\n`, "md")],
    report: [
      { label: "Engine", value: engine, tone: engine.startsWith("On this device —") ? "warn" : "neutral" },
      { label: "Source", value: `${text.length.toLocaleString("en-US")} characters` },
    ],
    text: summary,
  };
};

/* ------------------------------------------------------------ translate */

const BATCH_CHARS = 7_500;
const BATCH_SEGMENTS = 24;
const SEGMENT_CHARS = 3_800;

/** Splits text over the per-segment limit at sentence boundaries. */
function splitLong(s: string): string[] {
  if (s.length <= SEGMENT_CHARS) return [s];
  const out: string[] = [];
  let cur = "";
  for (const part of s.split(/(?<=[.!?])\s+/)) {
    if (cur && cur.length + part.length + 1 > SEGMENT_CHARS) {
      out.push(cur);
      cur = "";
    }
    cur = cur ? `${cur} ${part}` : part.slice(0, SEGMENT_CHARS);
  }
  if (cur) out.push(cur);
  return out;
}

export const translate: ToolRun = async ([f], options, ctx) => {
  const target = String(options.target ?? "");
  if (!target) throw invalid("Choose a language to translate into.");
  ctx.progress({ label: "Reading text" });
  const { blocks } = await documentText(f!, options);
  // Flatten into segments, remembering where each belongs.
  type Slot = { block: number; item?: number; parts: number[] };
  const segments: string[] = [];
  const slots: Slot[] = [];
  blocks.forEach((b, i) => {
    if (b.kind === "pagebreak") return;
    const add = (text: string, item?: number) => {
      const parts = splitLong(text).map((p) => segments.push(p) - 1);
      slots.push({ block: i, item, parts });
    };
    if (b.kind === "list") b.items.forEach((t, k) => add(t, k));
    else add(b.text);
  });
  const translated: string[] = Array(segments.length).fill("");
  let start = 0;
  while (start < segments.length) {
    throwIfAborted(ctx.signal);
    let end = start;
    let chars = 0;
    while (end < segments.length && end - start < BATCH_SEGMENTS && chars + segments[end]!.length <= BATCH_CHARS) chars += segments[end++]!.length;
    if (end === start) end++;
    ctx.progress({ value: start / segments.length, label: `Translating ${Math.round((start / segments.length) * 100)}%` });
    const res = await postJSON<{ translations: string[] }>("/ai/translate", { segments: segments.slice(start, end), source: options.source ?? "auto", target }, ctx.signal);
    res.translations.forEach((t, k) => (translated[start + k] = t));
    start = end;
  }
  const out: Structured[] = blocks.map((b) => (b.kind === "list" ? { ...b, items: [...b.items] } : { ...b }));
  for (const s of slots) {
    const text = s.parts.map((p) => translated[p] || segments[p]).join(" ");
    const b = out[s.block]!;
    if (b.kind === "list") b.items[s.item!] = text;
    else if (b.kind !== "pagebreak") b.text = text;
  }
  const doc = await PDFDocument.create();
  const flow = new Flow(doc, { size: paperSize("a4"), margin: 64 });
  if (target === "ja") flow.fonts.preferJapanese = true;
  const flowBlocks: Block[] = [];
  for (const b of out) {
    if (b.kind === "heading") flowBlocks.push(heading(b.text, b.level));
    else if (b.kind === "para") flowBlocks.push(para(b.text, { size: 11, lineHeight: 1.45, spaceAfter: 8, bold: b.bold }));
    else if (b.kind === "list") b.items.forEach((it, k) => flowBlocks.push(para(it, { size: 11, indent: 18, marker: b.ordered ? `${k + 1}.` : "•", spaceAfter: 3 })));
    else flowBlocks.push({ kind: "pagebreak" });
  }
  await flow.addAll(flowBlocks);
  doc.setTitle(`${stem(f!.name)} (${target})`);
  doc.setLanguage(target);
  return {
    files: [file(named(f!.name, target, "pdf"), await savePdf(doc), "pdf")],
    report: [
      { label: "Segments", value: String(segments.length) },
      { label: "Language", value: target },
      { label: "Layout", value: "Reflowed text; images and exact positions are not carried over" },
    ],
  };
};

/* ---------------------------------------------------- ask (BM25 + chat) */

export interface Chunk {
  page: number;
  text: string;
  terms: Map<string, number>;
  length: number;
}

export interface DocIndex {
  chunks: Chunk[];
  df: Map<string, number>;
  avgLength: number;
  pages: number;
}

/** Splits page text into overlapping ~1,200-character passages and indexes them. */
export function buildIndex(pages: { page: number; text: string }[]): DocIndex {
  const chunks: Chunk[] = [];
  for (const p of pages) {
    const paras = p.text.split(/\n{2,}/).map((s) => s.trim()).filter(Boolean);
    let cur = "";
    const push = () => {
      if (!cur.trim()) return;
      const ts = tokens(cur);
      const terms = new Map<string, number>();
      for (const t of ts) terms.set(t, (terms.get(t) ?? 0) + 1);
      chunks.push({ page: p.page, text: cur.trim(), terms, length: ts.length });
    };
    for (const para of paras) {
      if (cur && cur.length + para.length > 1200) {
        push();
        // Overlap: carry the last paragraph into the next passage.
        cur = cur.split(/\n\n/).at(-1)!.length < 400 ? `${cur.split(/\n\n/).at(-1)}\n\n` : "";
      }
      cur += `${para}\n\n`;
    }
    push();
  }
  const df = new Map<string, number>();
  for (const c of chunks) for (const t of c.terms.keys()) df.set(t, (df.get(t) ?? 0) + 1);
  const avgLength = chunks.reduce((s, c) => s + c.length, 0) / (chunks.length || 1);
  return { chunks, df, avgLength, pages: new Set(pages.map((p) => p.page)).size };
}

export function search(index: DocIndex, query: string, k = 6): Chunk[] {
  const q = [...new Set(tokens(query))];
  const N = index.chunks.length;
  const k1 = 1.4;
  const b = 0.75;
  const scored = index.chunks.map((c) => {
    let score = 0;
    for (const t of q) {
      const tf = c.terms.get(t) ?? 0;
      if (!tf) continue;
      const idf = Math.log(1 + (N - (index.df.get(t) ?? 0) + 0.5) / ((index.df.get(t) ?? 0) + 0.5));
      score += idf * ((tf * (k1 + 1)) / (tf + k1 * (1 - b + (b * c.length) / (index.avgLength || 1))));
    }
    return { c, score };
  });
  const hits = scored.filter((s) => s.score > 0).sort((a, b) => b.score - a.score);
  // Questions with no keyword overlap ("summarise this") get the opening passages.
  return (hits.length ? hits.map((h) => h.c) : index.chunks).slice(0, k);
}

export async function indexPdf(f: InputFile, password?: string): Promise<DocIndex> {
  const { pages } = await documentText(f, { password });
  return buildIndex(pages);
}

export interface ChatTurn {
  role: "user" | "assistant";
  content: string;
}

/** Streams an answer from Workers AI grounded in the best passages. */
export async function* ask(index: DocIndex, question: string, history: ChatTurn[], signal?: AbortSignal): AsyncGenerator<{ token?: string; sources?: number[] }> {
  const passages = search(index, question, 6).map((c) => ({ page: c.page, text: c.text.slice(0, 2400) }));
  yield { sources: [...new Set(passages.map((p) => p.page))].sort((a, b) => a - b) };
  const res = await post("/ai/chat", { question, passages, history: history.slice(-6).map((h) => ({ role: h.role, content: h.content.slice(0, 2000) })) }, signal);
  for await (const token of sseTokens(res)) yield { token };
}
