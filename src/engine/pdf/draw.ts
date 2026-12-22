import { CoreError, createCore } from "../../../core/js/tools-core.js";
import { ToolError, needPassword } from "../errors";
import { moduleSource } from "../modules";
import type { InputFile } from "../types";
import { vendorUrl } from "../vendored";

/*
 * Draws PDF pages with Tools' own renderer, the separate PDF module of the
 * Rust core (core/modules/tools-core-pdf.wasm). Only tools that draw
 * pages load it. Fonts a PDF names but does not embed are drawn with the
 * Liberation faces under /vendor/fonts/liberation, fetched only when a page
 * needs them.
 */

type Loader = (path: string) => Promise<Uint8Array>;

let loader: Loader = async (path) => {
  const base = (globalThis as { TOOLS_ASSET_BASE?: string }).TOOLS_ASSET_BASE ?? "";
  const res = await fetch(`${base}${vendorUrl(path)}`);
  if (!res.ok) throw new Error(`${path} could not be loaded (${res.status}).`);
  return new Uint8Array(await res.arrayBuffer());
};

/** Lets tests read the fonts from disk instead of fetching them. */
export function setDrawLoader(fn: Loader) {
  loader = fn;
}

const pdfCore = createCore();

/** Loads the PDF module once. Drawing does this itself; call it early to save the wait. */
export function loadPdfCore(): Promise<void> {
  if (pdfCore.ready()) return Promise.resolve();
  return pdfCore.init(moduleSource("pdf")).catch(() => {
    throw new ToolError("network", "Tools couldn't load its PDF engine. Check your connection, then reload the page and try again.");
  });
}

type Family = "sans" | "serif" | "mono" | "symbol" | "dingbats";
interface FontClass {
  family: Family;
  bold: boolean;
  italic: boolean;
}

const FACE: Partial<Record<Family, string>> = { sans: "LiberationSans", serif: "LiberationSerif", mono: "LiberationMono" };

function fontFile(c: FontClass): string | null {
  const face = FACE[c.family];
  if (!face) return null;
  const style = c.bold && c.italic ? "BoldItalic" : c.bold ? "Bold" : c.italic ? "Italic" : "Regular";
  return `fonts/liberation/${face}-${style}.ttf`;
}

/** Fallback faces handed to the renderer so far. The core keeps the last list it was given. */
const given = new Map<string, { family: Family; bold: boolean; italic: boolean; bytes: Uint8Array }>();

/** Loads the faces `needed` that are not loaded yet. `unavailable` collects faces that failed, so one document asks for each only once. */
async function provideFonts(needed: FontClass[], unavailable: Set<string>) {
  const missing = needed.filter((c) => {
    const file = fontFile(c);
    return file !== null && !given.has(file) && !unavailable.has(file);
  });
  if (!missing.length) return;
  await Promise.all(
    missing.map(async (c) => {
      const file = fontFile(c)!;
      // A font that fails to load is drawn without; the page still renders.
      const bytes = await loader(file).catch(() => null);
      if (bytes) given.set(file, { ...c, bytes });
      else unavailable.add(file);
    }),
  );
  pdfCore.call("pdf.fonts", { fonts: [...given.values()] });
}

function asToolError(e: unknown): unknown {
  if (!(e instanceof CoreError)) return e;
  switch (e.kind) {
    case "pdf_needs_password":
      return needPassword(e.details.wrong === true);
    case "pdf_not_pdf":
      return new ToolError("not_pdf", "This file is not a readable PDF. Try Repair PDF first.");
    case "pdf_encrypted":
      return new ToolError("unsupported", "This PDF is locked in a way Tools can't open. Remove the protection in the app that made it, then try again.");
    case "pdf_too_large":
      return new ToolError("too_large", "This page is too large to draw at that resolution. Choose a lower DPI and try again.");
    case "pdf_too_complex":
      return new ToolError("too_large", "This page has more drawing than Tools can handle. Try a lower DPI, or split the PDF and try again.");
    default:
      return new ToolError("damaged", "Tools couldn't draw this PDF. Try Repair PDF first.");
  }
}

export type AnyCanvas = OffscreenCanvas | HTMLCanvasElement;

function makeCanvas(w: number, h: number): AnyCanvas {
  if (typeof OffscreenCanvas !== "undefined") return new OffscreenCanvas(w, h);
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return c;
}

/** Hard cap so huge pages at high DPI do not exhaust memory (about 40 MP). */
const MAX_PIXELS = 40_000_000;

export async function canvasBytes(canvas: AnyCanvas, type: "image/jpeg" | "image/png" | "image/webp", quality?: number): Promise<Uint8Array> {
  const blob =
    "convertToBlob" in canvas
      ? await canvas.convertToBlob({ type, quality })
      : await new Promise<Blob>((resolve, reject) => (canvas as HTMLCanvasElement).toBlob((b) => (b ? resolve(b) : reject(new Error("encode failed"))), type, quality));
  return new Uint8Array(await blob.arrayBuffer());
}

export interface DrawnPage {
  canvas: AnyCanvas;
  /** Pixels per PDF point. */
  scale: number;
  width: number;
  height: number;
}

export interface PagePixels {
  /** RGBA, row by row. */
  data: Uint8Array;
  scale: number;
  width: number;
  height: number;
}

export interface PdfDrawing {
  pages: number;
  /** Page `index` as displayed, in points. */
  size(index: number): { width: number; height: number };
  /** Draws page `index` (from 0) at `dpi` into RGBA pixels on a white background. */
  pixels(index: number, dpi: number, options?: { annotations?: boolean }): Promise<PagePixels>;
  /**
   * Draws page `index` (from 0) at `dpi` on a white background. Drawing runs
   * synchronously in the core, so this first yields once to let the page
   * repaint progress when it runs on the main thread.
   */
  draw(index: number, dpi: number, options?: { annotations?: boolean }): Promise<DrawnPage>;
  close(): void;
}

/**
 * Opens a PDF for drawing. Each page fetches the fallback fonts it needs the
 * first time one is drawn; later pages reuse them.
 */
export async function openDrawing(input: InputFile | Uint8Array, password?: unknown, { annotations = true }: { annotations?: boolean } = {}): Promise<PdfDrawing> {
  await loadPdfCore();
  const bytes = input instanceof Uint8Array ? input : input.bytes;
  const pw = typeof password === "string" && password ? password : undefined;
  let opened: { handle: number; pages: number };
  try {
    opened = pdfCore.call("pdf.open", { bytes, password: pw });
  } catch (e) {
    throw asToolError(e);
  }
  const { handle } = opened;
  const unavailable = new Set<string>();
  let open = true;
  const pixels = async (index: number, dpi: number, { annotations: withAnnotations = annotations }: { annotations?: boolean } = {}): Promise<PagePixels> => {
    if (!open) throw new ToolError("damaged", "Tools couldn't draw this PDF. Try again.");
    await new Promise((resolve) => setTimeout(resolve, 0));
    try {
      await provideFonts(pdfCore.call<FontClass[]>("pdf.fontsNeeded", { handle, pages: [index], annotations: withAnnotations }), unavailable);
      if (!open) throw new ToolError("cancelled", "Drawing stopped.");
      const size = pdfCore.call<{ width: number; height: number }>("pdf.pageSize", { handle, page: index });
      let scale = dpi / 72;
      const area = size.width * size.height;
      if (area * scale * scale > MAX_PIXELS) scale = Math.sqrt(MAX_PIXELS / area);
      const image = pdfCore.call<{ width: number; height: number; data: Uint8Array }>("pdf.render", {
        handle,
        page: index,
        scale,
        annotations: withAnnotations,
        maxPixels: MAX_PIXELS + 1_000_000,
      });
      return { data: image.data, scale, width: image.width, height: image.height };
    } catch (e) {
      throw asToolError(e);
    }
  };
  return {
    pages: opened.pages,
    size(index) {
      try {
        return pdfCore.call<{ width: number; height: number }>("pdf.pageSize", { handle, page: index });
      } catch (e) {
        throw asToolError(e);
      }
    },
    pixels,
    async draw(index, dpi, options) {
      const image = await pixels(index, dpi, options);
      const canvas = makeCanvas(image.width, image.height);
      const g = canvas.getContext("2d") as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
      const frame = g.createImageData(image.width, image.height);
      frame.data.set(image.data);
      g.putImageData(frame, 0, 0);
      return { canvas, scale: image.scale, width: image.width, height: image.height };
    },
    close() {
      if (open) pdfCore.call("pdf.close", { handle });
      open = false;
    },
  };
}
