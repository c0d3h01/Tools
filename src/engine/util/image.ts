import { core } from "../core";
import { ToolError } from "../errors";

type ImageKind = "jpeg" | "png" | "gif" | "webp" | "bmp" | "tiff" | "avif";

export function sniffImage(b: Uint8Array): ImageKind | null {
  if (b[0] === 0xff && b[1] === 0xd8) return "jpeg";
  if (b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47) return "png";
  if (b[0] === 0x47 && b[1] === 0x49 && b[2] === 0x46) return "gif";
  if (b[0] === 0x42 && b[1] === 0x4d) return "bmp";
  if ((b[0] === 0x49 && b[1] === 0x49 && b[2] === 0x2a) || (b[0] === 0x4d && b[1] === 0x4d && b[3] === 0x2a)) return "tiff";
  const tag = String.fromCharCode(...b.subarray(8, 12));
  if (String.fromCharCode(...b.subarray(0, 4)) === "RIFF" && tag === "WEBP") return "webp";
  if (String.fromCharCode(...b.subarray(4, 8)) === "ftyp" && /avi[fs]/.test(String.fromCharCode(...b.subarray(8, 12)))) return "avif";
  return null;
}

interface JpegInfo {
  width: number;
  height: number;
  components: number;
  /** EXIF orientation, 1 when absent. */
  orientation: number;
  progressive: boolean;
}

/** Reads the frame header and EXIF orientation of a JPEG without decoding it. */
function jpegInfo(b: Uint8Array): JpegInfo | null {
  if (b[0] !== 0xff || b[1] !== 0xd8) return null;
  let orientation = 1;
  let i = 2;
  while (i + 4 < b.length) {
    if (b[i] !== 0xff) {
      i++;
      continue;
    }
    const marker = b[i + 1]!;
    if (marker === 0xd8 || (marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
      i += 2;
      continue;
    }
    const len = (b[i + 2]! << 8) | b[i + 3]!;
    if (marker === 0xe1 && String.fromCharCode(...b.subarray(i + 4, i + 8)) === "Exif") {
      orientation = exifOrientation(b.subarray(i + 10, i + 2 + len)) ?? 1;
    }
    if ((marker >= 0xc0 && marker <= 0xc3) || (marker >= 0xc5 && marker <= 0xc7) || (marker >= 0xc9 && marker <= 0xcb) || (marker >= 0xcd && marker <= 0xcf)) {
      return {
        height: (b[i + 5]! << 8) | b[i + 6]!,
        width: (b[i + 7]! << 8) | b[i + 8]!,
        components: b[i + 9]!,
        orientation,
        progressive: marker === 0xc2 || marker === 0xc6 || marker === 0xca || marker === 0xce,
      };
    }
    i += 2 + len;
  }
  return null;
}

function exifOrientation(t: Uint8Array): number | null {
  if (t.length < 8) return null;
  const le = t[0] === 0x49;
  const u16 = (o: number) => (le ? t[o]! | (t[o + 1]! << 8) : (t[o]! << 8) | t[o + 1]!);
  const u32 = (o: number) => (le ? (t[o]! | (t[o + 1]! << 8) | (t[o + 2]! << 16) | (t[o + 3]! << 24)) >>> 0 : ((t[o]! << 24) | (t[o + 1]! << 16) | (t[o + 2]! << 8) | t[o + 3]!) >>> 0);
  const ifd = u32(4);
  if (ifd + 2 > t.length) return null;
  const count = u16(ifd);
  for (let k = 0; k < count; k++) {
    const e = ifd + 2 + k * 12;
    if (e + 12 > t.length) break;
    if (u16(e) === 0x0112) return u16(e + 8);
  }
  return null;
}

function pngInfo(b: Uint8Array): { width: number; height: number; hasAlpha: boolean } | null {
  if (sniffImage(b) !== "png") return null;
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const colorType = b[25]!;
  return { width: dv.getUint32(16), height: dv.getUint32(20), hasAlpha: colorType === 4 || colorType === 6 };
}

/** An image ready for pdf-lib: JPEG or PNG bytes plus pixel size. */
export interface Embeddable {
  kind: "jpg" | "png";
  bytes: Uint8Array;
  width: number;
  height: number;
}

const hasCanvas = () => typeof OffscreenCanvas !== "undefined" && typeof createImageBitmap !== "undefined";

/**
 * Returns bytes pdf-lib can embed. JPEG (upright, RGB/grey) and PNG pass
 * through untouched; everything else is decoded by the browser, rotated
 * per EXIF, and re-encoded (PNG when it has transparency, else JPEG).
 */
export async function toEmbeddable(bytes: Uint8Array, name = "image"): Promise<Embeddable> {
  const kind = sniffImage(bytes);
  if (!kind) throw new ToolError("unsupported", `“${name}” is not an image these tools can read.`);
  if (kind === "jpeg") {
    const info = jpegInfo(bytes);
    if (info && info.orientation === 1 && info.components !== 4) return { kind: "jpg", bytes, width: info.width, height: info.height };
  }
  if (kind === "png") {
    const info = pngInfo(bytes)!;
    return { kind: "png", bytes, width: info.width, height: info.height };
  }
  if (!hasCanvas()) throw new ToolError("unsupported", `Converting ${kind.toUpperCase()} images needs a browser.`);
  const bitmap = await decodeBitmap(bytes, kind, name);
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const ctx = canvas.getContext("2d")!;
  ctx.drawImage(bitmap, 0, 0);
  bitmap.close();
  const alpha = kind !== "jpeg" && hasTransparency(ctx.getImageData(0, 0, canvas.width, canvas.height).data);
  const lossless = kind === "gif" || kind === "bmp" || kind === "tiff";
  if (alpha || lossless) {
    return { kind: "png", bytes: await encode(canvas, "image/png"), width: canvas.width, height: canvas.height };
  }
  return { kind: "jpg", bytes: await encode(canvas, "image/jpeg", 0.92), width: canvas.width, height: canvas.height };
}

export async function decodeBitmap(bytes: Uint8Array, kind = sniffImage(bytes), name = "image"): Promise<ImageBitmap> {
  try {
    if (kind === "tiff") {
      const page = core<{ width: number; height: number; data: Uint8Array }>("tiff.decode", { bytes });
      const rgba = new Uint8ClampedArray(page.data.buffer as ArrayBuffer, page.data.byteOffset, page.data.byteLength);
      return await createImageBitmap(new ImageData(rgba, page.width, page.height));
    }
    return await createImageBitmap(new Blob([bytes as BlobPart]), { imageOrientation: "from-image" });
  } catch {
    throw new ToolError("unsupported", `“${name}” could not be decoded. It may be damaged or use an unsupported variant.`);
  }
}

function hasTransparency(data: Uint8ClampedArray): boolean {
  for (let i = 3; i < data.length; i += 4) if (data[i]! < 255) return true;
  return false;
}

export async function encode(canvas: OffscreenCanvas, type: "image/png" | "image/jpeg" | "image/webp", quality?: number): Promise<Uint8Array> {
  const blob = await canvas.convertToBlob(quality === undefined ? { type } : { type, quality });
  return new Uint8Array(await blob.arrayBuffer());
}
