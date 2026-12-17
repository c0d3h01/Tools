import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { CoreError, core } from "~/engine/core";

interface Page {
  width: number;
  height: number;
  data: Uint8Array;
}

const pixel = (p: Page, x: number, y: number) => [...p.data.subarray((y * p.width + x) * 4, (y * p.width + x) * 4 + 4)];

describe("TIFF decoding in the core", () => {
  it("reads a JPEG-compressed TIFF", () => {
    const bytes = new Uint8Array(readFileSync(new URL("../../testdata/sample-jpeg.tif", import.meta.url)));
    const page = core<Page>("tiff.decode", { bytes });
    expect([page.width, page.height]).toEqual([160, 100]);
    expect(page.data.length).toBe(160 * 100 * 4);
    // The same values a reference decoder (libjpeg through libtiff) gives.
    expect(pixel(page, 0, 0)).toEqual([239, 239, 227, 255]);
    expect(pixel(page, 80, 40)).toEqual([73, 72, 228, 255]);
    expect(pixel(page, 159, 99)).toEqual([21, 3, 229, 255]);
  });

  it("refuses bytes that are not a TIFF", () => {
    expect(() => core("tiff.decode", { bytes: new Uint8Array([1, 2, 3, 4]) })).toThrow(CoreError);
  });
});
