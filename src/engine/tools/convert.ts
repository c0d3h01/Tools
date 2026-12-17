import { ToolError, throwIfAborted } from "../errors";
import { writeDocx, writePptx, writeXlsx, type DocxBlock } from "../office/write";
import { canvasBytes, openDrawing } from "../pdf/draw";
import { allText, openPdfjs, pageText } from "../pdf/pdfjs";
import { pagePlainText, structure, tableRows, type Structured } from "../text/structure";
import { bundle, csvCell, file, named, stem, textFile } from "../util/files";
import { parsePageList, range } from "../util/pages";
import type { OutputFile, ToolContext, ToolOptions, ToolRun } from "../types";
import type { PDFDocumentProxy } from "pdfjs-dist";

function selected(doc: PDFDocumentProxy, options: ToolOptions): number[] {
  return chosenPages(doc.numPages, options);
}

function chosenPages(count: number, options: ToolOptions): number[] {
  const list = parsePageList(options.pages, count);
  return list.length ? list : range(0, count - 1);
}

async function withText(f: Parameters<ToolRun>[0][number], options: ToolOptions, ctx: ToolContext) {
  const { doc, close } = await openPdfjs(f, options.password);
  try {
    const pages = selected(doc, options);
    ctx.progress({ label: "Reading text" });
    const texts = await allText(doc, pages);
    const chars = texts.reduce((s, p) => s + p.runs.reduce((a, r) => a + r.text.trim().length, 0), 0);
    return { doc, pages, texts, chars };
  } finally {
    await close();
  }
}

const NO_TEXT = "This PDF has no text layer — it is probably a scan. Run OCR PDF first, then convert the result.";

/* ----------------------------------------------------------------- text */

export const pdfToText: ToolRun = async ([f], options, ctx) => {
  const { pages, texts, chars } = await withText(f!, options, ctx);
  if (!chars) throw new ToolError("empty", NO_TEXT);
  const parts = texts.map((t, i) => (options.pageMarkers !== false ? `--- Page ${pages[i]! + 1} ---\n` : "") + pagePlainText(t));
  const text = parts.join(options.pageMarkers !== false ? "\n\n" : "\n\f");
  return {
    files: [textFile(named(f!.name, "", "txt"), text, "txt")],
    report: [
      { label: "Pages", value: String(pages.length) },
      { label: "Characters", value: chars.toLocaleString("en-US") },
    ],
  };
};

/* ------------------------------------------------------------- markdown */

export function toMarkdown(blocks: Structured[]): string {
  const esc = (s: string) => s.replace(/([\\`*_[\]#<>])/g, "\\$1").replace(/^(\d+)\. /, "$1\\. ");
  const out: string[] = [];
  for (const b of blocks) {
    if (b.kind === "heading") out.push(`${"#".repeat(b.level)} ${esc(b.text)}`);
    else if (b.kind === "para") out.push(b.bold ? `**${esc(b.text)}**` : esc(b.text));
    else if (b.kind === "list") out.push(b.items.map((it, i) => `${b.ordered ? `${i + 1}.` : "-"} ${esc(it)}`).join("\n"));
    else out.push(`<!-- page ${b.page} -->`);
  }
  return `${out.join("\n\n").trim()}\n`;
}

export const pdfToMarkdown: ToolRun = async ([f], options, ctx) => {
  const { texts, chars } = await withText(f!, options, ctx);
  if (!chars) throw new ToolError("empty", NO_TEXT);
  const blocks = structure(texts);
  const md = toMarkdown(blocks);
  return {
    files: [textFile(named(f!.name, "", "md"), md, "md")],
    report: [
      { label: "Headings", value: String(blocks.filter((b) => b.kind === "heading").length) },
      { label: "Paragraphs", value: String(blocks.filter((b) => b.kind === "para").length) },
    ],
    text: md.length < 4000 ? md : undefined,
  };
};

/* ----------------------------------------------------------------- word */

export const pdfToWord: ToolRun = async ([f], options, ctx) => {
  const { doc, close } = await openPdfjs(f!, options.password);
  try {
    const pages = range(0, doc.numPages - 1);
    const blocks: DocxBlock[] = [];
    const texts = [];
    for (const i of pages) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: i / pages.length, label: `Page ${i + 1} of ${pages.length}` });
      const page = await doc.getPage(i + 1);
      texts.push(await pageText(page));
      page.cleanup();
    }
    const chars = texts.reduce((s, p) => s + p.runs.length, 0);
    if (!chars && !options.images) throw new ToolError("empty", `${NO_TEXT} Or turn on “Include page images”.`);
    const structured = structure(texts);
    // Insert page images after each page's text when asked.
    let pageIndex = 0;
    const drawing = options.images ? await openDrawing(f!, options.password) : null;
    const pushImage = async (i: number) => {
      if (!drawing) return;
      const { canvas, width, height } = await drawing.draw(i, 110);
      blocks.push({ kind: "image", bytes: await canvasBytes(canvas, "image/jpeg", 0.8), format: "jpg", width: (width * 72) / 110, height: (height * 72) / 110 });
    };
    try {
      for (const b of structured) {
        if (b.kind === "pagebreak") {
          await pushImage(pageIndex);
          pageIndex++;
          blocks.push({ kind: "pagebreak" });
        } else blocks.push(b);
      }
      await pushImage(pageIndex);
    } finally {
      drawing?.close();
    }
    const bytes = writeDocx(blocks, { title: stem(f!.name) });
    return {
      files: [file(named(f!.name, "", "docx"), bytes, "docx")],
      report: [
        { label: "Pages", value: String(pages.length) },
        { label: "Headings", value: String(structured.filter((b) => b.kind === "heading").length) },
        { label: "Layout", value: "Text reflows as editable paragraphs; exact positioning is not kept" },
      ],
    };
  } finally {
    await close();
  }
};

/* ---------------------------------------------------------------- excel */

export const pdfToExcel: ToolRun = async ([f], options, ctx) => {
  const { pages, texts, chars } = await withText(f!, options, ctx);
  if (!chars) throw new ToolError("empty", NO_TEXT);
  const sheets = texts
    .map((t, i) => ({ name: `Page ${pages[i]! + 1}`, rows: dropEmptyColumns(tableRows(t)) }))
    .filter((s) => s.rows.length);
  if (options.format === "csv") {
    const csv = (rows: string[][]) => rows.map((r) => r.map(csvCell).join(",")).join("\r\n");
    const files: OutputFile[] = sheets.map((s) => textFile(`${stem(f!.name)}-${s.name.replace(" ", "-").toLowerCase()}.csv`, csv(s.rows), "csv"));
    return { files: bundle(files, named(f!.name, "csv", "zip")), report: [{ label: "Pages", value: String(sheets.length) }] };
  }
  return {
    files: [file(named(f!.name, "", "xlsx"), writeXlsx(sheets, { title: stem(f!.name) }), "xlsx")],
    report: [
      { label: "Sheets", value: `${sheets.length} (one per page)` },
      { label: "Rows", value: String(sheets.reduce((s, x) => s + x.rows.length, 0)) },
    ],
  };
};

function dropEmptyColumns(rows: string[][]): string[][] {
  const width = Math.max(0, ...rows.map((r) => r.length));
  const keep = range(0, width - 1).filter((c) => rows.some((r) => r[c]));
  return rows.map((r) => keep.map((c) => r[c] ?? ""));
}

/* --------------------------------------------------------------- images */

export const pdfToJpg: ToolRun = async ([f], options, ctx) => {
  const doc = await openDrawing(f!, options.password);
  try {
    const pages = chosenPages(doc.pages, options);
    const format = (["jpg", "png", "webp"].includes(String(options.format)) ? options.format : "jpg") as "jpg" | "png" | "webp";
    const mime = format === "jpg" ? "image/jpeg" : format === "png" ? "image/png" : "image/webp";
    const dpi = Number(options.dpi) || 150;
    const quality = Math.min(1, Math.max(0.4, Number(options.quality) || 0.88));
    const out: OutputFile[] = [];
    for (const [n, i] of pages.entries()) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: n / pages.length, label: `Rendering page ${i + 1}` });
      const { canvas } = await doc.draw(i, dpi);
      const bytes = await canvasBytes(canvas, mime, format === "png" ? undefined : quality);
      out.push(file(`${stem(f!.name)}-page-${String(i + 1).padStart(3, "0")}.${format}`, bytes, format));
    }
    return {
      files: bundle(out, named(f!.name, "images", "zip")),
      report: [
        { label: "Images", value: String(out.length) },
        { label: "Resolution", value: `${dpi} dpi` },
      ],
    };
  } finally {
    doc.close();
  }
};

export const pdfToPowerpoint: ToolRun = async ([f], options, ctx) => {
  const { doc, close } = await openPdfjs(f!, options.password);
  const drawing = await openDrawing(f!, options.password).catch(async (e) => {
    await close();
    throw e;
  });
  try {
    const dpi = Number(options.dpi) || 150;
    const first = await doc.getPage(1);
    const size = first.getViewport({ scale: 1 });
    const slides = [];
    for (let i = 0; i < doc.numPages; i++) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: i / doc.numPages, label: `Slide ${i + 1} of ${doc.numPages}` });
      const page = await doc.getPage(i + 1);
      const { canvas } = await drawing.draw(i, dpi);
      const text = await pageText(page);
      const notes = pagePlainText(text);
      slides.push({
        image: await canvasBytes(canvas, "image/jpeg", 0.88),
        format: "jpg" as const,
        alt: notes.replace(/\s+/g, " ").trim(),
        notes,
        width: text.width,
        height: text.height,
      });
      page.cleanup();
    }
    return {
      files: [file(named(f!.name, "", "pptx"), writePptx(slides, { width: size.width, height: size.height }, { title: stem(f!.name) }), "pptx")],
      report: [
        { label: "Slides", value: String(slides.length) },
        { label: "Layout", value: "Each page is a picture slide; its text is in the speaker notes" },
      ],
    };
  } finally {
    drawing.close();
    await close();
  }
};
