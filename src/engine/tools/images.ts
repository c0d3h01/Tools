import { PDFDocument, PDFName, PDFNumber, PDFRawStream } from "@cantoo/pdf-lib";
import { core } from "../core";
import { ToolError, invalid, throwIfAborted } from "../errors";
import { imageDrawSizes } from "../pdf/content";
import { collectGarbage, decodeImage, dedupeStreams, findImages } from "../pdf/images";
import { encryptionNote, openPdf, savePdf } from "../pdf/open";
import { paperSize } from "../pdf/paper";
import { bundle, file, formatBytes, named, pct, stem } from "../util/files";
import { decodeBitmap, encode, sniffImage, toEmbeddable, type Embeddable } from "../util/image";
import { parsePageList } from "../util/pages";
import type { InputFile, OutputFile, ToolOptions, ToolRun } from "../types";
import { vendorUrl } from "../vendored";

/* --------------------------------------------------------- images → PDF */

interface Placement {
  pageW: number;
  pageH: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Fits an image of `iw`×`ih` pixels onto a page chosen by the options. */
export function placeImage(iw: number, ih: number, options: ToolOptions): Placement {
  const margin = Math.max(0, Number(options.margin) || 0);
  const size = String(options.pageSize ?? "fit");
  if (size === "fit") {
    const dpi = Math.min(600, Math.max(48, Number(options.dpi) || 96));
    const w = (iw * 72) / dpi;
    const h = (ih * 72) / dpi;
    return { pageW: w + 2 * margin, pageH: h + 2 * margin, x: margin, y: margin, w, h };
  }
  let [pw, ph] = paperSize(size);
  const orientation = String(options.orientation ?? "auto");
  const landscape = orientation === "landscape" || (orientation === "auto" && iw > ih);
  if (landscape !== pw > ph) [pw, ph] = [ph, pw];
  const boxW = pw - 2 * margin;
  const boxH = ph - 2 * margin;
  if (boxW <= 0 || boxH <= 0) throw invalid("The margin is larger than the page.");
  const scale = Math.min(boxW / iw, boxH / ih);
  const w = iw * scale;
  const h = ih * scale;
  return { pageW: pw, pageH: ph, x: (pw - w) / 2, y: (ph - h) / 2, w, h };
}

async function addImagePage(doc: PDFDocument, e: Embeddable, options: ToolOptions) {
  const img = e.kind === "png" ? await doc.embedPng(e.bytes) : await doc.embedJpg(e.bytes);
  const p = placeImage(e.width, e.height, options);
  const page = doc.addPage([p.pageW, p.pageH]);
  page.drawImage(img, { x: p.x, y: p.y, width: p.w, height: p.h });
}

function outputName(files: InputFile[], suffix: string) {
  return files.length === 1 ? named(files[0]!.name, "", "pdf") : `${stem(files[0]!.name)}-and-${files.length - 1}-more${suffix ? `-${suffix}` : ""}.pdf`;
}

export const imagesToPdf: ToolRun = async (files, options, ctx) => {
  if (!files.length) throw invalid("Add at least one image.");
  const doc = await PDFDocument.create();
  for (const [i, f] of files.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / files.length, label: `Adding ${f.name}` });
    await addImagePage(doc, await toEmbeddable(f.bytes, f.name), options);
  }
  doc.setTitle(stem(files[0]!.name));
  return {
    files: [file(outputName(files, ""), await savePdf(doc), "pdf")],
    report: [{ label: "Pages", value: String(files.length) }],
  };
};

/* ---------------------------------------------------------- scan → PDF */

/** Greyscale, contrast and white-point stretch on RGBA pixels, in place. */
export function cleanScan(data: Uint8ClampedArray | Uint8Array, { grayscale = true, contrast = 1.2, whiten = true } = {}) {
  let lo = 0;
  let hi = 255;
  if (whiten) {
    // Levels from the luminance histogram: 1st and 92nd percentile, so the
    // paper (the brightest large area) maps to white.
    const hist = new Uint32Array(256);
    for (let i = 0; i < data.length; i += 4) hist[(data[i]! * 77 + data[i + 1]! * 150 + data[i + 2]! * 29) >> 8]!++;
    const total = data.length / 4;
    let acc = 0;
    for (let v = 0; v < 256; v++) {
      acc += hist[v]!;
      if (acc <= total * 0.01) lo = v;
      if (acc <= total * 0.92) hi = v;
    }
    if (hi - lo < 32) {
      lo = 0;
      hi = 255;
    }
  }
  const lut = new Uint8ClampedArray(256);
  for (let v = 0; v < 256; v++) {
    const stretched = ((v - lo) / Math.max(1, hi - lo)) * 255;
    lut[v] = (stretched - 128) * contrast + 128;
  }
  for (let i = 0; i < data.length; i += 4) {
    if (grayscale) {
      const y = lut[(data[i]! * 77 + data[i + 1]! * 150 + data[i + 2]! * 29) >> 8]!;
      data[i] = data[i + 1] = data[i + 2] = y;
    } else {
      data[i] = lut[data[i]!]!;
      data[i + 1] = lut[data[i + 1]!]!;
      data[i + 2] = lut[data[i + 2]!]!;
    }
  }
}

const SCAN_MAX_EDGE = 3508; // A4 at 300 dpi

export const scanToPdf: ToolRun = async (files, options, ctx) => {
  if (!files.length) throw invalid("Add at least one photo.");
  if (typeof OffscreenCanvas === "undefined") throw new ToolError("unsupported", "Scan clean-up needs a browser with OffscreenCanvas.");
  const doc = await PDFDocument.create();
  for (const [i, f] of files.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / files.length, label: `Cleaning ${f.name}` });
    const bitmap = await decodeBitmap(f.bytes, sniffImage(f.bytes), f.name);
    const scale = Math.min(1, SCAN_MAX_EDGE / Math.max(bitmap.width, bitmap.height));
    const w = Math.round(bitmap.width * scale);
    const h = Math.round(bitmap.height * scale);
    const canvas = new OffscreenCanvas(w, h);
    const g = canvas.getContext("2d")!;
    g.drawImage(bitmap, 0, 0, w, h);
    bitmap.close();
    const pixels = g.getImageData(0, 0, w, h);
    cleanScan(pixels.data, { grayscale: options.grayscale !== false, contrast: Number(options.contrast) || 1, whiten: options.whiten !== false });
    g.putImageData(pixels, 0, 0);
    const bytes = await encode(canvas, "image/jpeg", 0.82);
    await addImagePage(doc, { kind: "jpg", bytes, width: w, height: h }, { ...options, pageSize: options.pageSize ?? "a4" });
  }
  return {
    files: [file(outputName(files, "scan"), await savePdf(doc), "pdf")],
    report: [{ label: "Pages", value: String(files.length) }],
  };
};

/* ------------------------------------------------------- extract images */

function rgbaToPng(data: Uint8Array, width: number, height: number): Uint8Array {
  return core<Uint8Array>("png.encode", { width, height, data, colors: 0 });
}

export const extractImages: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  const pages = parsePageList(options.pages, doc.getPageCount());
  const minSize = Math.max(0, Number(options.minSize) || 0);
  const found = findImages(doc, pages.length ? pages : doc.getPageIndices());
  const out: OutputFile[] = [];
  let skippedSmall = 0;
  let unreadable = 0;
  for (const [i, img] of found.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / Math.max(1, found.length), label: `Image ${i + 1} of ${found.length}` });
    if (img.width < minSize && img.height < minSize) {
      skippedSmall++;
      continue;
    }
    // Soft masks are listed on their own only when a page draws them directly.
    const decoded = decodeImage(img.stream, doc);
    if (!decoded) {
      unreadable++;
      continue;
    }
    const base = `${stem(f!.name)}-p${img.pages[0]! + 1}-${String(out.length + 1).padStart(3, "0")}`;
    if (decoded.kind === "jpg") {
      out.push(file(`${base}.jpg`, decoded.bytes, "jpg"));
    } else if (decoded.kind === "jp2") {
      out.push(file(`${base}.jp2`, decoded.bytes, "jp2"));
    } else {
      out.push(file(`${base}.png`, rgbaToPng(decoded.data, decoded.width, decoded.height), "png"));
    }
  }
  if (!out.length) {
    const why = found.length
      ? skippedSmall
        ? `All ${found.length} images are smaller than ${minSize}px. Lower the size limit to include them.`
        : "The images in this PDF use encodings that cannot be exported here (CCITT fax or JBIG2)."
      : "No raster images were found on the selected pages. Vector drawings are not images.";
    throw new ToolError("empty", why);
  }
  return {
    files: bundle(out, named(f!.name, "images", "zip")),
    report: [
      { label: "Images", value: String(out.length) },
      ...(skippedSmall ? [{ label: "Skipped (small)", value: String(skippedSmall) }] : []),
      ...(unreadable ? [{ label: "Skipped (unsupported encoding)", value: String(unreadable), tone: "warn" as const }] : []),
    ],
  };
};

/* ------------------------------------------------------------- compress */

const LEVELS = {
  light: { dpi: 300, quality: 0.85 },
  balanced: { dpi: 150, quality: 0.75 },
  high: { dpi: 110, quality: 0.62 },
  extreme: { dpi: 72, quality: 0.5 },
} as const;

/**
 * Largest size (in points) at which each image is drawn, read from the page
 * content streams. Images that are not drawn by page content (patterns,
 * annotations) fall back to the size of the largest page that uses them.
 */
function drawnSizes(doc: PDFDocument): Map<string, { width: number; height: number }> {
  const sizes = imageDrawSizes(doc);
  for (const img of findImages(doc, doc.getPageIndices())) {
    const key = img.ref.toString();
    if (sizes.has(key)) continue;
    let edge = 0;
    for (const p of img.pages) {
      const { width, height } = doc.getPage(p).getSize();
      edge = Math.max(edge, width, height);
    }
    sizes.set(key, { width: edge, height: edge });
  }
  return sizes;
}

async function recompress(
  stream: PDFRawStream,
  doc: PDFDocument,
  target: { width: number; height: number },
  quality: number,
  grayscale: boolean,
): Promise<{ bytes: Uint8Array; width: number; height: number } | null> {
  const d = stream.dict;
  // Stencil masks and colour-key masks depend on exact pixel values, which JPEG does not keep.
  if (d.get(PDFName.of("ImageMask")) || d.get(PDFName.of("Mask"))) return null;
  // A soft mask stays as it is and keeps working with a resized image, unless it is premultiplied (/Matte).
  const smask = doc.context.lookup(d.get(PDFName.of("SMask")));
  if (smask instanceof PDFRawStream && smask.dict.get(PDFName.of("Matte"))) return null;
  const bpc = d.get(PDFName.of("BitsPerComponent"));
  if (bpc instanceof PDFNumber && bpc.asNumber() === 1) return null; // bilevel scans compress better as they are
  const decoded = decodeImage(stream, doc);
  if (!decoded) return null;
  const { width, height } = decoded;
  // Keep enough pixels for the larger of the two drawn dimensions, never upscale.
  const scale = Math.min(1, Math.max(target.width / width, target.height / height));
  const w = Math.max(1, Math.round(width * scale));
  const h = Math.max(1, Math.round(height * scale));
  let source: ImageBitmap;
  if (decoded.kind === "jp2") return null;
  if (decoded.kind === "jpg") {
    if (scale > 0.9 && !grayscale) return null; // already a JPEG at about the right size
    if (decoded.components === 4) return null; // CMYK JPEGs decode inconsistently in browsers
    source = await createImageBitmap(new Blob([decoded.bytes as BlobPart], { type: "image/jpeg" }));
  } else {
    // The alpha comes from the soft mask, which is kept separately; encode the colour only.
    if (decoded.hasAlpha) for (let p = 3; p < decoded.data.length; p += 4) decoded.data[p] = 255;
    const pixels = new ImageData(new Uint8ClampedArray(decoded.data.buffer as ArrayBuffer, decoded.data.byteOffset, decoded.data.byteLength), width, height);
    source = await createImageBitmap(pixels);
  }
  const canvas = new OffscreenCanvas(w, h);
  const g = canvas.getContext("2d")!;
  g.imageSmoothingQuality = "high";
  g.drawImage(source, 0, 0, w, h);
  source.close();
  if (grayscale) {
    const px = g.getImageData(0, 0, w, h);
    cleanScan(px.data, { grayscale: true, contrast: 1, whiten: false });
    g.putImageData(px, 0, 0);
  }
  return { bytes: await encode(canvas, "image/jpeg", quality), width: w, height: h };
}

export const compress: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  const level = LEVELS[String(options.level ?? "balanced") as keyof typeof LEVELS] ?? LEVELS.balanced;
  const grayscale = Boolean(options.grayscale);
  const canEncode = typeof OffscreenCanvas !== "undefined";
  let recompressed = 0;
  if (canEncode) {
    const sizes = drawnSizes(doc);
    const images = findImages(doc, doc.getPageIndices());
    for (const [i, img] of images.entries()) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: (i / Math.max(1, images.length)) * 0.9, label: `Image ${i + 1} of ${images.length}` });
      const drawn = sizes.get(img.ref.toString()) ?? { width: 842, height: 842 };
      const target = { width: (drawn.width / 72) * level.dpi, height: (drawn.height / 72) * level.dpi };
      let result: Awaited<ReturnType<typeof recompress>> = null;
      try {
        result = await recompress(img.stream, doc, target, level.quality, grayscale);
      } catch {
        result = null; // keep the original image when a codec fails
      }
      if (!result || result.bytes.length >= img.stream.contents.length * 0.95) continue;
      const dict = doc.context.obj({
        Type: "XObject",
        Subtype: "Image",
        Width: result.width,
        Height: result.height,
        // Canvas JPEGs are always three-channel, even when the pixels are grey.
        ColorSpace: "DeviceRGB",
        BitsPerComponent: 8,
        Filter: "DCTDecode",
      });
      for (const key of ["Interpolate", "SMask", "Intent"]) {
        const v = img.stream.dict.get(PDFName.of(key));
        if (v) dict.set(PDFName.of(key), v);
      }
      doc.context.assign(img.ref, doc.context.stream(result.bytes, dict as never));
      recompressed++;
    }
  }
  ctx.progress({ value: 0.95, label: "Packing objects" });
  const duplicates = dedupeStreams(doc);
  const removed = collectGarbage(doc);
  doc.catalog.delete(PDFName.of("PieceInfo"));
  const bytes = await savePdf(doc);
  const smaller = bytes.length < f!.bytes.length;
  const result = smaller ? bytes : f!.bytes;
  return {
    files: [file(named(f!.name, "compressed", "pdf"), result, "pdf")],
    report: [
      { label: "Before", value: formatBytes(f!.bytes.length) },
      { label: "After", value: formatBytes(result.length) },
      { label: "Change", value: smaller ? pct(f!.bytes.length, bytes.length) : "Already optimal — original kept", tone: smaller ? "good" : "neutral" },
      { label: "Images recompressed", value: String(recompressed) },
      ...(duplicates ? [{ label: "Duplicate images and fonts merged", value: String(duplicates) }] : []),
      ...(removed ? [{ label: "Unused objects removed", value: String(removed) }] : []),
      ...(!canEncode ? [{ label: "Images", value: "Left as they are (no image encoder available)", tone: "warn" as const }] : []),
      ...encryptionNote(doc),
    ],
  };
};

/* --------------------------------------------------------------- repair */

type QpdfModule = {
  FS: { writeFile(path: string, data: Uint8Array): void; readFile(path: string): Uint8Array; unlink(path: string): void };
  callMain(args: string[]): number;
};

let qpdfLoader: (() => Promise<QpdfModule>) | null = null;

/** Lets tests or hosts provide qpdf differently (e.g. from node_modules). */
export function setQpdfLoader(fn: () => Promise<QpdfModule>) {
  qpdfLoader = fn;
}

async function loadQpdf(): Promise<QpdfModule> {
  if (qpdfLoader) return qpdfLoader();
  const mod = (await import("@neslinesli93/qpdf-wasm")).default as unknown as (o: object) => Promise<QpdfModule>;
  return mod({ locateFile: () => vendorUrl("qpdf/qpdf.wasm"), noInitialRun: true, print: () => {}, printErr: () => {} });
}

export const repair: ToolRun = async ([f], options, ctx) => {
  const notes: string[] = [];
  let bytes: Uint8Array | null = null;
  ctx.progress({ label: "Rebuilding with qpdf" });
  try {
    const qpdf = await loadQpdf();
    qpdf.FS.writeFile("/in.pdf", f!.bytes);
    const args = ["--object-streams=generate", "--compress-streams=y", "--decode-level=generalized", "--recompress-flate"];
    const pw = String(options.password ?? "");
    if (pw) args.push(`--password=${pw}`, "--decrypt");
    const code = qpdf.callMain([...args, "/in.pdf", "/out.pdf"]);
    // qpdf exits 3 when it succeeded with warnings, the normal case for damaged files.
    if (code === 0 || code === 3) {
      bytes = qpdf.FS.readFile("/out.pdf");
      notes.push(code === 3 ? "qpdf rebuilt the file and fixed structural damage" : "qpdf rewrote the file; no damage found");
      qpdf.FS.unlink("/out.pdf");
    } else notes.push(`qpdf could not read the file (exit ${code})`);
    qpdf.FS.unlink("/in.pdf");
  } catch (e) {
    notes.push(`qpdf unavailable (${e instanceof Error ? e.message : "load failed"})`);
  }
  throwIfAborted(ctx.signal);
  if (!bytes) {
    ctx.progress({ label: "Trying pdf-lib recovery" });
    const doc = await openPdf(f!, options.password);
    if (!doc.getPageCount()) throw new ToolError("damaged", "No pages could be recovered from this file.");
    bytes = await savePdf(doc);
    notes.push("pdf-lib re-parsed the objects it could read and wrote a fresh file");
  }
  // Verify the output opens and count pages.
  const check = await PDFDocument.load(bytes, { ignoreEncryption: true, throwOnInvalidObject: false, updateMetadata: false });
  return {
    files: [file(named(f!.name, "repaired", "pdf"), bytes, "pdf")],
    report: [
      { label: "Pages recovered", value: String(check.getPageCount()), tone: "good" },
      { label: "Size", value: `${formatBytes(f!.bytes.length)} → ${formatBytes(bytes.length)}` },
      ...notes.map((n) => ({ label: "Recovery", value: n })),
    ],
    text: notes.join("\n"),
  };
};
