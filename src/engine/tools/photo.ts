import { core, isCoreError, loadCore } from "../core";
import { ToolError, invalid, throwIfAborted } from "../errors";
import { bundle, formatBytes, named, pct, stem, MIME } from "../util/files";
import { decodeBitmap, encode, sniffImage } from "../util/image";
import { stripMetadata, type MetadataScan } from "../util/metadata";
import type { InputFile, OutputFile, ReportItem, ToolContext, ToolOptions, ToolRun } from "../types";

/*
 * Image tools: compress, resize, convert, crop, rotate and clean. They run in
 * the tool worker. The browser decodes, draws and encodes with
 * OffscreenCanvas; sizes, trimming, turning, transparency checks and
 * metadata removal are done by Tools' Rust core, so they can be tested
 * without a browser.
 */

type OutFormat = "jpeg" | "png" | "webp";

const EXT: Record<OutFormat, "jpg" | "png" | "webp"> = { jpeg: "jpg", png: "png", webp: "webp" };

/* ------------------------------------------------------------ geometry */

export interface Size {
  width: number;
  height: number;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Scales `w`×`h` to fit inside `maxW`×`maxH` (0 = unbounded). Never enlarges. */
export function fitWithin(w: number, h: number, maxW: number, maxH: number): Size {
  return core<Size>("image.fitWithin", { width: w, height: h, maxWidth: maxW, maxHeight: maxH });
}

/** Target size for Resize. Percent mode may enlarge; pixel mode fills blanks from the aspect ratio. */
export function resizeTarget(w: number, h: number, options: ToolOptions): Size {
  try {
    return core<Size>("image.resizeTarget", {
      width: w,
      height: h,
      mode: String(options.mode ?? "percent"),
      percent: Number(options.percent),
      toWidth: Number(options.width),
      toHeight: Number(options.height),
      keepAspect: options.keepAspect !== false,
    });
  } catch (e) {
    if (isCoreError(e, "no_target_size")) throw invalid("Enter a width, a height or both.");
    throw e;
  }
}

/** The largest rectangle of the given aspect ratio (such as "16:9") inside the image, placed by `anchor`. */
export function cropToRatio(w: number, h: number, ratio: string, anchor = "center"): Rect {
  try {
    return core<Rect>("image.cropToRatio", { width: w, height: h, ratio, anchor });
  } catch (e) {
    if (isCoreError(e, "unknown_ratio")) throw invalid("Choose an aspect ratio.");
    throw e;
  }
}

/** A hand-drawn crop in whole pixels, kept inside the image. Without one, the area the editor starts with. */
export function cropToArea(w: number, h: number, area: unknown, shape = "free"): Rect {
  const stage = { stageWidth: w, stageHeight: h };
  try {
    const chosen = (area as { [key: string]: number } | null | undefined) ?? core<{ [key: string]: number }>("editor.start", { ...stage, shape });
    return core<Rect>("editor.pixels", { ...stage, area: chosen });
  } catch (e) {
    if (isCoreError(e, "unknown_ratio")) throw invalid("Choose a shape.");
    if (isCoreError(e)) throw invalid("Draw the crop area again.");
    throw e;
  }
}

/** Canvas pixels as plain bytes, which is what the core takes. */
const bytesOf = (data: Uint8ClampedArray | Uint8Array) => new Uint8Array(data.buffer, data.byteOffset, data.byteLength);

/**
 * Bounding box of the content inside a uniform border. The border colour is
 * the most common of the four corners; a pixel counts as content when any
 * channel differs from it by more than `tolerance`. Returns null when the
 * whole image is border.
 */
export function trimBox(data: Uint8ClampedArray | Uint8Array, w: number, h: number, tolerance = 16): Rect | null {
  return core<Rect | null>("image.trimBox", { width: w, height: h, data: bytesOf(data), tolerance });
}

/** Output pixel size for a rotation, rounded to quarter turns. */
export function rotatedSize(w: number, h: number, degrees: number): Size {
  return core<Size>("image.rotatedSize", { width: w, height: h, degrees });
}

/* -------------------------------------------------------------- canvas */

interface Decoded {
  input: InputFile;
  kind: NonNullable<ReturnType<typeof sniffImage>>;
  bitmap: ImageBitmap;
}

async function decode(f: InputFile): Promise<Decoded> {
  if (typeof OffscreenCanvas === "undefined") throw new ToolError("unsupported", "Image tools need a browser.");
  const kind = sniffImage(f.bytes);
  if (!kind) throw new ToolError("unsupported", `“${f.name}” is not an image these tools can read. Use JPG, PNG, WebP, GIF, BMP, TIFF or AVIF.`);
  return { input: f, kind, bitmap: await decodeBitmap(f.bytes, kind, f.name) };
}

function canvas(w: number, h: number) {
  const c = new OffscreenCanvas(w, h);
  const g = c.getContext("2d")!;
  g.imageSmoothingEnabled = true;
  g.imageSmoothingQuality = "high";
  return { c, g };
}

/**
 * Draws `src` at a new size. Large reductions halve in steps first, which
 * keeps fine detail from aliasing the way a single bilinear pass does.
 */
function scaled(src: CanvasImageSource & { width: number; height: number }, w: number, h: number): OffscreenCanvas {
  let cur: CanvasImageSource & { width: number; height: number } = src;
  while (cur.width / 2 >= w && cur.height / 2 >= h) {
    const half = canvas(Math.max(w, Math.floor(cur.width / 2)), Math.max(h, Math.floor(cur.height / 2)));
    half.g.drawImage(cur, 0, 0, half.c.width, half.c.height);
    cur = half.c;
  }
  const out = canvas(w, h);
  out.g.drawImage(cur, 0, 0, w, h);
  return out.c;
}

function pixelsOf(c: OffscreenCanvas) {
  return { width: c.width, height: c.height, data: bytesOf(c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data) };
}

function hasAlpha(c: OffscreenCanvas): boolean {
  return core<boolean>("image.hasAlpha", pixelsOf(c));
}

/** JPEG has no transparency: flatten onto a solid colour first. */
function flatten(c: OffscreenCanvas, background: string): OffscreenCanvas {
  const out = canvas(c.width, c.height);
  out.g.fillStyle = background;
  out.g.fillRect(0, 0, c.width, c.height);
  out.g.drawImage(c, 0, 0);
  return out.c;
}

async function encodeAs(c: OffscreenCanvas, format: OutFormat, quality: number, options: { background?: string; pngColors?: number } = {}): Promise<Uint8Array> {
  if (format === "jpeg") return encode(flatten(c, options.background ?? "#ffffff"), "image/jpeg", quality);
  if (format === "webp") return encode(c, "image/webp", quality);
  const colors = options.pngColors ?? 0;
  if (!colors) return encode(c, "image/png");
  // Lossy PNG: reduce to a palette in Tools' core, which keeps PNG's sharp
  // edges and transparency at a fraction of the size.
  const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
  const data = new Uint8Array(d.buffer, d.byteOffset, d.byteLength);
  return core<Uint8Array>("png.encode", { width: c.width, height: c.height, data, colors });
}

/** The natural output format for a source: keep JPEG/PNG/WebP, otherwise PNG when transparent, else JPEG. */
function naturalFormat(kind: Decoded["kind"], c: OffscreenCanvas): OutFormat {
  if (kind === "jpeg" || kind === "png" || kind === "webp") return kind;
  return hasAlpha(c) ? "png" : "jpeg";
}

function toCanvas(bitmap: ImageBitmap): OffscreenCanvas {
  const { c, g } = canvas(bitmap.width, bitmap.height);
  g.drawImage(bitmap, 0, 0);
  return c;
}

function out(name: string, suffix: string, format: OutFormat, bytes: Uint8Array): OutputFile {
  const ext = EXT[format];
  return { name: named(name, suffix, ext), type: MIME[ext], bytes };
}

async function eachImage(files: InputFile[], ctx: ToolContext, zipSuffix: string, run: (d: Decoded) => Promise<OutputFile>) {
  if (!files.length) throw invalid("Add at least one image.");
  await loadCore();
  const results: OutputFile[] = [];
  let before = 0;
  let after = 0;
  for (const [i, f] of files.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / files.length, label: files.length > 1 ? `Image ${i + 1} of ${files.length}` : `Working on ${f.name}` });
    const d = await decode(f);
    try {
      const o = await run(d);
      before += f.bytes.length;
      after += o.bytes.length;
      results.push(o);
    } finally {
      d.bitmap.close();
    }
  }
  return { files: bundle(results, `${stem(files[0]!.name)}${files.length > 1 ? `-and-${files.length - 1}-more` : ""}-${zipSuffix}.zip`), before, after, results };
}

const sizeReport = (before: number, after: number, count: number): ReportItem[] => [
  ...(count > 1 ? [{ label: "Images", value: String(count) }] : []),
  { label: "Before", value: formatBytes(before) },
  { label: "After", value: formatBytes(after) },
  { label: "Change", value: pct(before, after), tone: after < before ? "good" : after > before ? "warn" : "neutral" },
];

/* ------------------------------------------------------------ compress */

const MAX_SIDE: Record<string, number> = { keep: 0, "4k": 3840, "2k": 2560, hd: 1920, web: 1280, small: 800 };

/**
 * Finds the highest quality whose output fits `targetBytes` by bisection
 * (seven rounds pin quality to under 1%). Returns the smallest attempt when
 * even the floor is too big, so the caller can step the size down.
 */
async function fitQuality(c: OffscreenCanvas, format: "jpeg" | "webp", targetBytes: number, background: string) {
  let lo = 0.2;
  let hi = 0.95;
  const smallest = await encodeAs(c, format, lo, { background });
  if (smallest.length > targetBytes) return { bytes: smallest, fits: false };
  let best = smallest;
  for (let k = 0; k < 7; k++) {
    const q = (lo + hi) / 2;
    const b = await encodeAs(c, format, q, { background });
    if (b.length <= targetBytes) {
      best = b;
      lo = q;
    } else hi = q;
  }
  return { bytes: best, fits: true };
}

export const compressImage: ToolRun = async (files, options, ctx) => {
  const quality = Math.min(0.95, Math.max(0.3, Number(options.quality) || 0.75));
  const maxSide = MAX_SIDE[String(options.maxSide ?? "keep")] ?? 0;
  const targetKB = Math.max(0, Number(options.targetKB) || 0);
  const choice = String(options.format ?? "auto");
  let keptOriginal = 0;
  const r = await eachImage(files, ctx, "compressed", async ({ input, kind, bitmap }) => {
    const size = fitWithin(bitmap.width, bitmap.height, maxSide, maxSide);
    let c = size.width === bitmap.width && size.height === bitmap.height ? toCanvas(bitmap) : scaled(bitmap, size.width, size.height);
    const format: OutFormat = choice === "auto" ? naturalFormat(kind, c) : (choice as OutFormat);
    let bytes: Uint8Array;
    if (targetKB && format !== "png") {
      let attempt = await fitQuality(c, format, targetKB * 1024, "#ffffff");
      // Still too big at the lowest quality: shrink 15% at a time.
      for (let k = 0; !attempt.fits && k < 8; k++) {
        c = scaled(c, Math.max(1, Math.round(c.width * 0.85)), Math.max(1, Math.round(c.height * 0.85)));
        attempt = await fitQuality(c, format, targetKB * 1024, "#ffffff");
      }
      bytes = attempt.bytes;
    } else {
      // PNG quality maps to palette size: 0.95 keeps it lossless.
      const pngColors = quality >= 0.95 ? 0 : quality >= 0.8 ? 256 : quality >= 0.6 ? 128 : 64;
      bytes = await encodeAs(c, format, quality, { pngColors });
    }
    // Never hand back something bigger than what came in, unless the format changed.
    if (format === kind && bytes.length >= input.bytes.length && !maxSide && !targetKB) {
      keptOriginal++;
      return { name: input.name, type: MIME[EXT[format]], bytes: input.bytes };
    }
    return out(input.name, "compressed", format, bytes);
  });
  return {
    files: r.files,
    report: [
      ...sizeReport(r.before, r.after, files.length),
      ...(keptOriginal ? [{ label: "Already optimal", value: `${keptOriginal} kept as is`, tone: "neutral" as const }] : []),
    ],
  };
};

/* -------------------------------------------------------------- resize */

export const resizeImage: ToolRun = async (files, options, ctx) => {
  let last: Size = { width: 0, height: 0 };
  const r = await eachImage(files, ctx, "resized", async ({ input, kind, bitmap }) => {
    const t = resizeTarget(bitmap.width, bitmap.height, options);
    if (t.width * t.height > 268_000_000) throw invalid("That size is too large for a browser to draw. Keep it under 16,000 pixels a side.");
    last = t;
    const c = scaled(bitmap, t.width, t.height);
    const format = naturalFormat(kind, c);
    return out(input.name, `${t.width}x${t.height}`, format, await encodeAs(c, format, 0.92));
  });
  return {
    files: r.files,
    report: [...(files.length === 1 ? [{ label: "New size", value: `${last.width} × ${last.height} px` }] : [{ label: "Images", value: String(files.length) }]), { label: "File size", value: formatBytes(r.after) }],
  };
};

/* ------------------------------------------------------------- convert */

export const convertImage: ToolRun = async (files, options, ctx) => {
  const format = String(options.to ?? "jpeg") as OutFormat;
  if (!(format in EXT)) throw invalid("Choose JPG, PNG or WebP.");
  const quality = Math.min(1, Math.max(0.3, Number(options.quality) || 0.9));
  const background = String(options.background || "#ffffff");
  const r = await eachImage(files, ctx, EXT[format], async ({ input, bitmap }) => {
    const c = toCanvas(bitmap);
    return out(input.name, "", format, await encodeAs(c, format, quality, { background }));
  });
  return { files: r.files, report: [{ label: "Format", value: EXT[format].toUpperCase() }, ...sizeReport(r.before, r.after, files.length).slice(1)] };
};

/* ---------------------------------------------------------------- crop */

export const cropImage: ToolRun = async (files, options, ctx) => {
  const mode = String(options.mode ?? "area");
  const areas = Array.isArray(options.areas) ? options.areas : [];
  let last: Rect | null = null;
  const r = await eachImage(files, ctx, "cropped", async ({ input, kind, bitmap }) => {
    let rect: Rect;
    if (mode === "trim") {
      const src = toCanvas(bitmap);
      const { data } = pixelsOf(src);
      const box = trimBox(data, src.width, src.height, Math.min(120, Math.max(0, Number(options.tolerance) || 16)));
      if (!box) throw new ToolError("empty", `“${input.name}” is a single flat colour, so there is nothing to trim to.`);
      const pad = Math.max(0, Math.round(Number(options.padding) || 0));
      rect = {
        x: Math.max(0, box.x - pad),
        y: Math.max(0, box.y - pad),
        width: Math.min(bitmap.width, box.x + box.width + pad) - Math.max(0, box.x - pad),
        height: Math.min(bitmap.height, box.y + box.height + pad) - Math.max(0, box.y - pad),
      };
    } else if (mode === "area") {
      rect = cropToArea(bitmap.width, bitmap.height, areas[files.indexOf(input)], String(options.shape ?? "free"));
    } else {
      rect = cropToRatio(bitmap.width, bitmap.height, String(options.ratio ?? "1:1"), String(options.anchor ?? "center"));
    }
    last = rect;
    const { c, g } = canvas(rect.width, rect.height);
    g.drawImage(bitmap, rect.x, rect.y, rect.width, rect.height, 0, 0, rect.width, rect.height);
    const format = naturalFormat(kind, c);
    return out(input.name, "cropped", format, await encodeAs(c, format, 0.92));
  });
  const box = last as Rect | null;
  return { files: r.files, report: files.length === 1 && box ? [{ label: "New size", value: `${box.width} × ${box.height} px` }] : [{ label: "Images", value: String(files.length) }] };
};

/* -------------------------------------------------------------- rotate */

export const rotateImage: ToolRun = async (files, options, ctx) => {
  const degrees = Number(options.angle ?? 90);
  const flipH = Boolean(options.flipH);
  const flipV = Boolean(options.flipV);
  if (!(degrees % 360) && !flipH && !flipV) throw invalid("Pick a turn or a flip.");
  const r = await eachImage(files, ctx, "rotated", async ({ input, kind, bitmap }) => {
    // Quarter turns and flips move whole pixels, so nothing is resampled.
    const turned = core<{ width: number; height: number; data: Uint8Array }>("image.transform", { ...pixelsOf(toCanvas(bitmap)), degrees, flipH, flipV });
    const { c, g } = canvas(turned.width, turned.height);
    g.putImageData(new ImageData(new Uint8ClampedArray(turned.data.buffer as ArrayBuffer, turned.data.byteOffset, turned.data.byteLength), turned.width, turned.height), 0, 0);
    const format = naturalFormat(kind, c);
    return out(input.name, "rotated", format, await encodeAs(c, format, 0.95));
  });
  return { files: r.files, report: [{ label: files.length > 1 ? "Images" : "Turned", value: files.length > 1 ? String(files.length) : `${((degrees % 360) + 360) % 360}°${flipH ? ", flipped across" : ""}${flipV ? ", flipped up-down" : ""}` }] };
};

/* --------------------------------------------------------------- clean */

const describe = (s: MetadataScan) =>
  [s.gps && "location", s.exif && "camera details", s.xmp && "XMP", s.iptc && "IPTC", s.comments && "comments"].filter(Boolean) as string[];

export const cleanImage: ToolRun = async (files, _options, ctx) => {
  if (!files.length) throw invalid("Add at least one image.");
  await loadCore();
  const results: OutputFile[] = [];
  const kinds = new Set<string>();
  let gps = 0;
  let reencoded = 0;
  for (const [i, f] of files.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / files.length, label: `Cleaning ${f.name}` });
    const kind = sniffImage(f.bytes);
    if (!kind) throw new ToolError("unsupported", `“${f.name}” is not an image these tools can read.`);
    if (kind === "jpeg" || kind === "png" || kind === "webp") {
      const s = stripMetadata(f.bytes, f.name);
      describe(s.found).forEach((k) => kinds.add(k));
      if (s.found.gps) gps++;
      results.push(out(f.name, "clean", kind, s.bytes));
    } else {
      // Other formats: redraw the pixels, which carries no metadata at all.
      const d = await decode(f);
      try {
        const c = toCanvas(d.bitmap);
        const format = hasAlpha(c) ? "png" : "jpeg";
        results.push(out(f.name, "clean", format, await encodeAs(c, format, 0.95)));
        reencoded++;
        kinds.add("all embedded data");
      } finally {
        d.bitmap.close();
      }
    }
  }
  const before = files.reduce((n, f) => n + f.bytes.length, 0);
  const after = results.reduce((n, f) => n + f.bytes.length, 0);
  return {
    files: bundle(results, `${stem(files[0]!.name)}${files.length > 1 ? `-and-${files.length - 1}-more` : ""}-clean.zip`),
    report: [
      { label: "Removed", value: kinds.size ? [...kinds].join(", ") : "nothing to remove", tone: kinds.size ? "good" : "neutral" },
      ...(gps ? [{ label: "Location data", value: `found in ${gps} and removed`, tone: "warn" as const }] : []),
      ...(reencoded ? [{ label: "Redrawn", value: `${reencoded} (format has no safe lossless path)` }] : []),
      { label: "Size", value: `${formatBytes(before)} → ${formatBytes(after)}` },
    ],
  };
};
