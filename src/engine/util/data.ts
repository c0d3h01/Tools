import { core } from "../core";

/*
 * Helpers for the Files & data tools. Base64, file sniffing and ICO packing
 * run in Tools' Rust core (`loadCore()` must have finished); the colour maths
 * is plain TypeScript.
 */

/* ------------------------------------------------------------ Base64 */

export function toBase64(bytes: Uint8Array, wrap = 0): string {
  return core<string>("base64.encode", { bytes, wrap });
}

export interface DecodedBase64 {
  bytes: Uint8Array;
  /** MIME type from a data: URI prefix, when there was one. */
  mime?: string;
}

/**
 * Decodes standard or URL-safe Base64, with or without padding, line breaks or
 * a data: URI prefix. Throws a `CoreError` of kind `base64_character` (with the
 * 1-based `position`) or `base64_short`.
 */
export function fromBase64(input: string): DecodedBase64 {
  const r = core<{ bytes: Uint8Array; mime: string | null }>("base64.decode", { text: input });
  return r.mime ? { bytes: r.bytes, mime: r.mime } : { bytes: r.bytes };
}

/* ------------------------------------------------------------ file sniffing */

const EXT_BY_MIME: Record<string, string> = {
  "application/pdf": "pdf",
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/gif": "gif",
  "image/webp": "webp",
  "image/svg+xml": "svg",
  "image/x-icon": "ico",
  "image/avif": "avif",
  "application/zip": "zip",
  "application/json": "json",
  "text/plain": "txt",
  "text/html": "html",
  "text/csv": "csv",
  "audio/mpeg": "mp3",
  "video/mp4": "mp4",
};

export const MIME_BY_EXT: Record<string, string> = Object.fromEntries(Object.entries(EXT_BY_MIME).map(([m, e]) => [e, m]));
Object.assign(MIME_BY_EXT, { jpeg: "image/jpeg", htm: "text/html", md: "text/markdown", xml: "application/xml", js: "text/javascript", css: "text/css", docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document", xlsx: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", pptx: "application/vnd.openxmlformats-officedocument.presentationml.presentation" });

/** Guesses an extension and MIME type from the first bytes, then from a declared MIME type. */
export function sniffFile(b: Uint8Array, declared?: string): { ext: string; mime: string } {
  return core<{ ext: string; mime: string }>("sniff", { bytes: b, declared });
}

/* ------------------------------------------------------------ ICO */

/** Packs PNG images into one .ico file (PNG-in-ICO, supported since Windows Vista and by every browser). */
export function buildIco(images: { size: number; png: Uint8Array }[]): Uint8Array {
  return core<Uint8Array>("ico.build", { images: images.map(({ size, png }) => ({ size, png })) });
}

/* ------------------------------------------------------------ colour */

function luminance(hex: string): number {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return 0;
  const n = parseInt(m[1]!, 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!;
}

export function contrastRatio(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x! + 0.05) / (y! + 0.05);
}

export function isDarker(a: string, b: string): boolean {
  return luminance(a) < luminance(b);
}
