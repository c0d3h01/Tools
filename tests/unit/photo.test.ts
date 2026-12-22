import UPNG from "@cantoo/pdf-lib/upng";
import { describe, expect, it } from "vitest";
import { cropToArea, cropToRatio, fitWithin, resizeTarget, rotatedSize, trimBox } from "~/engine/tools/photo";
import { readExif, stripJpeg, stripPng, stripWebp } from "~/engine/util/metadata";
import { fixture } from "./helpers";

/* ----------------------------------------------------------- fixtures */

/** TIFF block with orientation and a GPS IFD pointer, little-endian. */
function tiff(orientation: number, gps: boolean): number[] {
  const entries = gps ? 2 : 1;
  const out = [0x49, 0x49, 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00, entries, 0x00];
  out.push(0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, orientation, 0x00, 0x00, 0x00);
  if (gps) out.push(0x25, 0x88, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00);
  out.push(0, 0, 0, 0);
  return out;
}

const seg = (marker: number, payload: number[]) => [0xff, marker, (payload.length + 2) >> 8, (payload.length + 2) & 0xff, ...payload];
const str = (s: string) => [...s].map((c) => c.charCodeAt(0));

function jpeg({ orientation = 1, gps = false } = {}): Uint8Array {
  return Uint8Array.from([
    0xff, 0xd8,
    ...seg(0xe0, [...str("JFIF"), 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]),
    ...seg(0xe1, [...str("Exif"), 0, 0, ...tiff(orientation, gps)]),
    ...seg(0xe1, [...str("http://ns.adobe.com/xap/1.0/"), 0, ...str("<x:xmpmeta/>")]),
    ...seg(0xe2, [...str("ICC_PROFILE"), 0, 1, 1, 9, 9]),
    ...seg(0xed, [...str("Photoshop 3.0"), 0]),
    ...seg(0xfe, str("shot on a phone")),
    ...seg(0xc0, [8, 0, 2, 0, 3, 1, 1, 0x11, 0]),
    ...seg(0xda, [1, 1, 0, 0, 0x3f, 0]),
    0x12, 0x34, 0xff, 0x00, 0x56,
    0xff, 0xd9,
  ]);
}

const has = (b: Uint8Array, text: string) => Buffer.from(b).includes(Buffer.from(text, "latin1"));

/* -------------------------------------------------------------- tests */

describe("readExif", () => {
  it("reads orientation and spots a GPS block", () => {
    expect(readExif(Uint8Array.from(tiff(6, true)))).toEqual({ orientation: 6, gps: true });
    expect(readExif(Uint8Array.from(tiff(1, false)))).toEqual({ orientation: 1, gps: false });
  });
});

describe("cropToArea", () => {
  it("lands on whole pixels inside the image", () => {
    expect(cropToArea(400, 300, { x: 10.4, y: 10.6, width: 20.2, height: 20.2 })).toEqual({ x: 10, y: 11, width: 21, height: 20 });
    expect(cropToArea(400, 300, { x: 390, y: 290, width: 500, height: 500 })).toEqual({ x: 0, y: 0, width: 400, height: 300 });
  });

  it("starts from the frame the editor shows when nothing was drawn", () => {
    expect(cropToArea(400, 300, null)).toEqual({ x: 40, y: 30, width: 320, height: 240 });
    expect(cropToArea(400, 300, undefined, "1:1")).toEqual({ x: 50, y: 0, width: 300, height: 300 });
  });

  it("asks again for an area or shape it can't use", () => {
    expect(() => cropToArea(400, 300, { x: 1 })).toThrow("Draw the crop area again.");
    expect(() => cropToArea(400, 300, null, "2:1:3")).toThrow("Choose a shape.");
  });
});

describe("stripJpeg", () => {
  it("drops EXIF, XMP, IPTC and comments but keeps ICC and the image data", () => {
    const src = jpeg({ gps: true });
    const { bytes, found } = stripJpeg(src);
    expect(found).toMatchObject({ exif: true, gps: true, xmp: true, iptc: true, comments: true });
    expect(has(bytes, "Exif")).toBe(false);
    expect(has(bytes, "adobe.com")).toBe(false);
    expect(has(bytes, "Photoshop")).toBe(false);
    expect(has(bytes, "shot on a phone")).toBe(false);
    expect(has(bytes, "ICC_PROFILE")).toBe(true);
    expect(has(bytes, "JFIF")).toBe(true);
    // Entropy-coded data and EOI are untouched at the end.
    expect([...bytes.slice(-7)]).toEqual([0x12, 0x34, 0xff, 0x00, 0x56, 0xff, 0xd9]);
    expect(bytes.length).toBeLessThan(src.length);
  });

  it("keeps a rotated photo upright with an orientation-only EXIF", () => {
    const { bytes, found } = stripJpeg(jpeg({ orientation: 6, gps: true }));
    expect(found.orientation).toBe(6);
    expect(has(bytes, "Exif")).toBe(true);
    const at = Buffer.from(bytes).indexOf(Buffer.from("Exif", "latin1"));
    expect(readExif(bytes.subarray(at + 6))).toEqual({ orientation: 6, gps: false });
  });

  it("rejects non-JPEG bytes", () => {
    expect(() => stripJpeg(Uint8Array.from([1, 2, 3]))).toThrow();
  });
});

describe("stripPng", () => {
  it("removes text chunks and leaves a decodable image", () => {
    const src = fixture("sample-image.png", "image/png").bytes;
    const img = UPNG.decode(src.buffer.slice(src.byteOffset, src.byteOffset + src.byteLength) as ArrayBuffer);
    const rgba = new Uint8Array(UPNG.toRGBA8(img)[0]!);
    // Insert a tEXt chunk after IHDR (8 + 25 bytes).
    const text = Uint8Array.from([0, 0, 0, 12, ...str("tEXt"), ...str("Author"), 0, ...str("Harsh"), 0, 0, 0, 0]);
    const withText = new Uint8Array([...src.subarray(0, 33), ...text, ...src.subarray(33)]);
    const { bytes, found } = stripPng(withText);
    expect(found.comments).toBe(true);
    expect(has(bytes, "Author")).toBe(false);
    const back = UPNG.decode(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer);
    expect(new Uint8Array(UPNG.toRGBA8(back)[0]!)).toEqual(rgba);
  });
});

describe("stripWebp", () => {
  it("drops EXIF and XMP chunks, clears flags and fixes the RIFF size", () => {
    const chunk = (type: string, data: number[]) => [...str(type), data.length & 0xff, (data.length >> 8) & 0xff, 0, 0, ...data, ...(data.length & 1 ? [0] : [])];
    const vp8x = chunk("VP8X", [0x0c, 0, 0, 0, 9, 0, 0, 9, 0, 0]);
    const body = [...str("WEBP"), ...vp8x, ...chunk("VP8 ", [1, 2, 3, 4]), ...chunk("EXIF", tiff(1, true)), ...chunk("XMP ", str("<x/>"))];
    const size = body.length;
    const src = Uint8Array.from([...str("RIFF"), size & 0xff, (size >> 8) & 0xff, 0, 0, ...body]);
    const { bytes, found } = stripWebp(src);
    expect(found).toMatchObject({ exif: true, gps: true, xmp: true });
    expect(has(bytes, "EXIF")).toBe(false);
    expect(has(bytes, "XMP ")).toBe(false);
    expect(bytes[20]! & 0x0c).toBe(0);
    expect(bytes[4]! | (bytes[5]! << 8)).toBe(bytes.length - 8);
  });
});

describe("geometry", () => {
  it("fits inside a box without enlarging", () => {
    expect(fitWithin(4000, 3000, 1920, 1920)).toEqual({ width: 1920, height: 1440 });
    expect(fitWithin(800, 600, 1920, 1920)).toEqual({ width: 800, height: 600 });
    expect(fitWithin(800, 600, 0, 0)).toEqual({ width: 800, height: 600 });
  });

  it("resizes by percent or pixels", () => {
    expect(resizeTarget(1000, 500, { mode: "percent", percent: 50 })).toEqual({ width: 500, height: 250 });
    expect(resizeTarget(1000, 500, { mode: "pixels", width: 400, height: 0 })).toEqual({ width: 400, height: 200 });
    expect(resizeTarget(1000, 500, { mode: "pixels", width: 0, height: 100 })).toEqual({ width: 200, height: 100 });
    expect(resizeTarget(1000, 500, { mode: "pixels", width: 400, height: 400 })).toEqual({ width: 400, height: 200 });
    expect(resizeTarget(1000, 500, { mode: "pixels", width: 400, height: 400, keepAspect: false })).toEqual({ width: 400, height: 400 });
    expect(() => resizeTarget(1000, 500, { mode: "pixels", width: 0, height: 0 })).toThrow(/width/);
  });

  it("crops the largest box of a ratio", () => {
    expect(cropToRatio(4000, 3000, "1:1")).toEqual({ x: 500, y: 0, width: 3000, height: 3000 });
    expect(cropToRatio(4000, 3000, "16:9", "top")).toEqual({ x: 0, y: 0, width: 4000, height: 2250 });
    expect(cropToRatio(4000, 3000, "16:9", "bottom").y).toBe(750);
    expect(cropToRatio(1080, 1920, "1:1", "left")).toEqual({ x: 0, y: 420, width: 1080, height: 1080 });
  });

  it("swaps sides for quarter turns", () => {
    expect(rotatedSize(400, 300, 90)).toEqual({ width: 300, height: 400 });
    expect(rotatedSize(400, 300, 180)).toEqual({ width: 400, height: 300 });
    expect(rotatedSize(400, 300, -90)).toEqual({ width: 300, height: 400 });
  });
});

describe("trimBox", () => {
  function image(w: number, h: number, box: { x: number; y: number; w: number; h: number }) {
    const d = new Uint8ClampedArray(w * h * 4).fill(255);
    for (let y = box.y; y < box.y + box.h; y++)
      for (let x = box.x; x < box.x + box.w; x++) {
        const o = (y * w + x) * 4;
        d[o] = 20;
        d[o + 1] = 40;
        d[o + 2] = 60;
      }
    return d;
  }

  it("finds content inside a white border", () => {
    expect(trimBox(image(50, 40, { x: 7, y: 5, w: 20, h: 12 }), 50, 40)).toEqual({ x: 7, y: 5, width: 20, height: 12 });
  });

  it("returns null for a blank image", () => {
    expect(trimBox(new Uint8ClampedArray(10 * 10 * 4).fill(255), 10, 10)).toBeNull();
  });

  it("ignores near-white noise within tolerance", () => {
    const d = image(30, 30, { x: 10, y: 10, w: 5, h: 5 });
    d[0] = 245;
    expect(trimBox(d, 30, 30, 16)).toEqual({ x: 10, y: 10, width: 5, height: 5 });
  });
});
