import { loadCore } from "./core";
import type { ToolRun } from "./types";

/*
 * Where each tool runs. "worker" tools use only Tools' Rust core, pdf-lib, qpdf and
 * OffscreenCanvas, so they run in a dedicated Web Worker and never block
 * the page; that includes tools that only draw PDF pages, which the core
 * does. "main" tools need pdf.js text, DOMParser or the network, so they
 * run on the main thread (pdf.js still does its heavy lifting in its own
 * worker, and OCR reads pages in a worker of its own).
 */

type Loader = () => Promise<ToolRun>;

export const WORKER_TOOLS: Record<string, Loader> = {
  merge: () => import("./tools/organize").then((m) => m.merge),
  split: () => import("./tools/organize").then((m) => m.split),
  "remove-pages": () => import("./tools/organize").then((m) => m.removePages),
  "extract-pages": () => import("./tools/organize").then((m) => m.extractPages),
  rotate: () => import("./tools/organize").then((m) => m.rotate),
  crop: () => import("./tools/organize").then((m) => m.crop),
  "n-up": () => import("./tools/organize").then((m) => m.nUp),
  booklet: () => import("./tools/organize").then((m) => m.booklet),
  compress: () => import("./tools/images").then((m) => m.compress),
  repair: () => import("./tools/images").then((m) => m.repair),
  "jpg-to-pdf": () => import("./tools/images").then((m) => m.imagesToPdf),
  "scan-to-pdf": () => import("./tools/images").then((m) => m.scanToPdf),
  "extract-images": () => import("./tools/images").then((m) => m.extractImages),
  "word-to-pdf": () => import("./tools/office").then((m) => m.wordToPdf),
  "powerpoint-to-pdf": () => import("./tools/office").then((m) => m.powerpointToPdf),
  "excel-to-pdf": () => import("./tools/office").then((m) => m.excelToPdf),
  "page-numbers": () => import("./tools/stamp").then((m) => m.pageNumbers),
  watermark: () => import("./tools/stamp").then((m) => m.watermark),
  metadata: () => import("./tools/document").then((m) => m.metadata),
  protect: () => import("./tools/document").then((m) => m.protect),
  unlock: () => import("./tools/document").then((m) => m.unlock),
  "fill-form": () => import("./tools/document").then((m) => m.fillForm),
  "export-form": () => import("./tools/document").then((m) => m.exportForm),
  "compress-image": () => import("./tools/photo").then((m) => m.compressImage),
  "resize-image": () => import("./tools/photo").then((m) => m.resizeImage),
  "convert-image": () => import("./tools/photo").then((m) => m.convertImage),
  "crop-image": () => import("./tools/photo").then((m) => m.cropImage),
  "rotate-image": () => import("./tools/photo").then((m) => m.rotateImage),
  "clean-image": () => import("./tools/photo").then((m) => m.cleanImage),
  "make-favicon": () => import("./tools/data").then((m) => m.makeFavicon),
  "hash-file": () => import("./tools/data").then((m) => m.hashFile),
  "zip-files": () => import("./tools/data").then((m) => m.zipFiles),
  unzip: () => import("./tools/data").then((m) => m.unzipFile),
  base64: () => import("./tools/data").then((m) => m.base64),
  "format-json": () => import("./tools/data").then((m) => m.formatJson),
  "csv-to-json": () => import("./tools/data").then((m) => m.csvToJson),
  "json-to-csv": () => import("./tools/data").then((m) => m.jsonToCsv),
  "qr-code": () => import("./tools/data").then((m) => m.qrCode),
  pdfa: () => import("./tools/raster").then((m) => m.pdfa),
  flatten: () => import("./tools/raster").then((m) => m.flatten),
  "pdf-to-jpg": () => import("./tools/convert").then((m) => m.pdfToJpg),
};

export const MAIN_TOOLS: Record<string, Loader> = {
  ocr: () => import("./tools/recognize").then((m) => m.ocr),
  redact: () => import("./tools/recognize").then((m) => m.redact),
  compare: () => import("./tools/recognize").then((m) => m.compare),
  "pdf-to-word": () => import("./tools/convert").then((m) => m.pdfToWord),
  "pdf-to-powerpoint": () => import("./tools/convert").then((m) => m.pdfToPowerpoint),
  "pdf-to-excel": () => import("./tools/convert").then((m) => m.pdfToExcel),
  "pdf-to-text": () => import("./tools/convert").then((m) => m.pdfToText),
  "pdf-to-markdown": () => import("./tools/convert").then((m) => m.pdfToMarkdown),
  "html-to-pdf": () => import("./tools/html").then((m) => m.htmlToPdf),
};

/** Tools that always draw PDF pages, so they need the core's PDF module as well. */
export const DRAWS_PAGES: ReadonlySet<string> = new Set(["pdfa", "flatten", "pdf-to-jpg", "ocr", "redact", "compare"]);

/** Loads a tool's code and the parts of the core it always needs, without running it. */
export async function prepare(load: Loader, tool: string): Promise<ToolRun> {
  const [run] = await Promise.all([
    load(),
    // Shared helpers such as bundle() call the core synchronously.
    loadCore(),
    DRAWS_PAGES.has(tool) ? import("./pdf/draw").then((m) => m.loadPdfCore()) : undefined,
  ]);
  return run;
}
