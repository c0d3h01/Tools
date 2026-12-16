import { ToolError } from "../errors";
import { core, isCoreError } from "../core";

/*
 * Lossless metadata removal for JPEG, PNG and WebP, done by Tools' Rust core
 * (`loadCore()` must have finished). The pixel data is copied byte for byte;
 * only the containers' metadata blocks are dropped, so there is no generation
 * loss. JPEG keeps APP0 (JFIF), ICC profiles and APP14 Adobe, and a rotated
 * photo keeps a tiny orientation-only EXIF so it still displays upright.
 */

export interface MetadataScan {
  /** EXIF block present (camera, dates, software). */
  exif: boolean;
  /** GPS coordinates inside the EXIF block. */
  gps: boolean;
  xmp: boolean;
  /** IPTC / Photoshop resource block. */
  iptc: boolean;
  /** Text comments (JPEG COM, PNG tEXt/zTXt/iTXt). */
  comments: boolean;
  /** EXIF orientation, 1 when absent. */
  orientation: number;
}

export interface StripResult {
  bytes: Uint8Array;
  found: MetadataScan;
}

/** Reads orientation and the GPS pointer from a TIFF-structured EXIF payload (after "Exif\0\0"). */
export function readExif(t: Uint8Array): { orientation: number; gps: boolean } {
  return core<{ orientation: number; gps: boolean }>("image.readExif", { bytes: t });
}

/** A minimal APP1 EXIF segment that carries only the orientation tag. */
export function orientationSegment(orientation: number): Uint8Array {
  return core<Uint8Array>("image.orientationSegment", { orientation });
}

/** Strips a JPEG, PNG or WebP, whichever `b` is. `name` is used in error messages. */
export function stripMetadata(b: Uint8Array, name = "This image"): StripResult {
  try {
    return core<StripResult>("image.stripMetadata", { bytes: b });
  } catch (e) {
    const who = name === "This image" ? name : `“${name}”`;
    if (isCoreError(e, "damaged")) throw new ToolError("damaged", `${who} is damaged, so its photo data can't be removed safely. Open it in an image app, save a new copy and try again.`);
    if (isCoreError(e, "unsupported")) throw new ToolError("unsupported", `${who} isn't a JPG, PNG or WebP image.`);
    throw e;
  }
}

const isJpeg = (b: Uint8Array) => b[0] === 0xff && b[1] === 0xd8;
const isPng = (b: Uint8Array) => b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47;
const isWebp = (b: Uint8Array) => String.fromCharCode(...b.subarray(0, 4)) === "RIFF" && String.fromCharCode(...b.subarray(8, 12)) === "WEBP";

function only(check: (b: Uint8Array) => boolean, what: string) {
  return (b: Uint8Array): StripResult => {
    if (!check(b)) throw new ToolError("unsupported", `This isn't a ${what} image.`);
    return stripMetadata(b);
  };
}

/** Drops EXIF/XMP, IPTC, comments and unknown APPn segments from a JPEG. */
export const stripJpeg = only(isJpeg, "JPG");
/** Drops text and time chunks and EXIF from a PNG. */
export const stripPng = only(isPng, "PNG");
/** Drops EXIF and XMP chunks from a WebP and clears their VP8X flags. */
export const stripWebp = only(isWebp, "WebP");
