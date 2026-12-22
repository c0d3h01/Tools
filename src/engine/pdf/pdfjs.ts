import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";
import type { TextItem } from "pdfjs-dist/types/src/display/api";
import { ToolError, needPassword } from "../errors";
import type { InputFile } from "../types";
import { vendorUrl } from "../vendored";

/*
 * pdf.js access for tools that need text positions. Pages are drawn by
 * Tools' own renderer (./draw.ts). In the browser pdf.js parses in its own
 * worker; assets (CMaps, standard fonts, JPEG 2000/JBIG2 wasm, ICC profiles)
 * are self-hosted under /vendor/pdfjs.
 */

type PdfjsModule = typeof import("pdfjs-dist");

let loader: () => Promise<PdfjsModule> = async () => {
  const mod = await import("pdfjs-dist");
  mod.GlobalWorkerOptions.workerSrc = vendorUrl("pdfjs/pdf.worker.min.mjs");
  return mod;
};
let assetBase = vendorUrl("pdfjs/");
let cached: Promise<PdfjsModule> | null = null;

/** Tests swap in the legacy Node build. */
export function setPdfjs(fn: () => Promise<PdfjsModule>, base?: string) {
  loader = fn;
  cached = null;
  if (base !== undefined) assetBase = base;
}

export function pdfjs(): Promise<PdfjsModule> {
  return (cached ??= loader());
}

interface OpenedPdf {
  doc: PDFDocumentProxy;
  close: () => Promise<void>;
}

export async function openPdfjs(input: InputFile | Uint8Array, password?: unknown): Promise<OpenedPdf> {
  const lib = await pdfjs();
  const bytes = input instanceof Uint8Array ? input : input.bytes;
  const pw = typeof password === "string" && password ? password : undefined;
  const task = lib.getDocument({
    // pdf.js transfers the buffer to its worker; give it a copy.
    data: bytes.slice(),
    password: pw,
    cMapUrl: `${assetBase}cmaps/`,
    cMapPacked: true,
    standardFontDataUrl: `${assetBase}standard_fonts/`,
    wasmUrl: `${assetBase}wasm/`,
    iccUrl: `${assetBase}iccs/`,
    verbosity: 0,
  });
  try {
    const doc = await task.promise;
    return { doc, close: () => task.destroy() };
  } catch (e) {
    await task.destroy().catch(() => {});
    const name = (e as { name?: string })?.name;
    if (name === "PasswordException") throw needPassword(Boolean(pw));
    if (name === "InvalidPDFException") throw new ToolError("not_pdf", "This file is not a readable PDF. Try Repair PDF first.");
    throw new ToolError("damaged", "pdf.js could not read this file. Try Repair PDF first.");
  }
}

/* ----------------------------------------------------------------- text */

export interface TextRun {
  text: string;
  /** Left, baseline and width in PDF points, origin top-left of the displayed page. */
  x: number;
  y: number;
  w: number;
  size: number;
  font: string;
  bold: boolean;
  italic: boolean;
}

export interface PageText {
  width: number;
  height: number;
  runs: TextRun[];
}

/** Text runs with display-space positions (rotation and crop applied). */
export async function pageText(page: PDFPageProxy): Promise<PageText> {
  const viewport = page.getViewport({ scale: 1 });
  const content = await page.getTextContent({ includeMarkedContent: false });
  const styles = content.styles as Record<string, { fontFamily?: string }>;
  const runs: TextRun[] = [];
  for (const item of content.items as TextItem[]) {
    if (!("str" in item) || !item.str) continue;
    const [a, b, c, d, e, f] = item.transform as number[];
    const [x, y] = viewport.convertToViewportPoint(e!, f!) as [number, number];
    const size = Math.hypot(c!, d!) || Math.hypot(a!, b!) || 10;
    const fontName = item.fontName ?? "";
    const family = styles[fontName]?.fontFamily ?? "";
    const id = `${fontName} ${family}`.toLowerCase();
    runs.push({
      text: item.str,
      x,
      y,
      w: item.width,
      size,
      font: family,
      bold: /bold|black|heavy|semibold|demi/.test(id),
      italic: /italic|oblique/.test(id),
    });
  }
  return { width: viewport.width, height: viewport.height, runs };
}

export async function allText(doc: PDFDocumentProxy, pages: number[]): Promise<PageText[]> {
  const out: PageText[] = [];
  for (const i of pages) {
    const page = await doc.getPage(i + 1);
    out.push(await pageText(page));
    page.cleanup();
  }
  return out;
}
