import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { openDrawing } from "~/engine/pdf/draw";

const sample = () => new Uint8Array(readFileSync(new URL("../../testdata/sample.pdf", import.meta.url)));

/** Share of pixels that are clearly darker than the white page. */
function inked(data: Uint8Array): number {
  let dark = 0;
  for (let k = 0; k < data.length; k += 4) if (data[k]! + data[k + 1]! + data[k + 2]! < 384) dark++;
  return dark / (data.length / 4);
}

describe("PDF drawing in the core", () => {
  it("draws every page of the sample, text included", async () => {
    const pdf = await openDrawing(sample());
    try {
      expect(pdf.pages).toBeGreaterThan(1);
      for (let i = 0; i < pdf.pages; i++) {
        const page = await pdf.pixels(i, 72);
        expect(page.data.length).toBe(page.width * page.height * 4);
        expect(page.scale).toBe(1);
        // Pages whose fonts are not embedded draw with the Liberation fallbacks,
        // so none of them comes out blank.
        expect(inked(page.data)).toBeGreaterThan(0.002);
      }
    } finally {
      pdf.close();
    }
  });

  it("scales with the resolution asked for", async () => {
    const pdf = await openDrawing(sample());
    try {
      const small = await pdf.pixels(0, 72);
      const large = await pdf.pixels(0, 144);
      expect(large.scale).toBe(2);
      expect(Math.abs(large.width - small.width * 2)).toBeLessThanOrEqual(2);
      expect(Math.abs(large.height - small.height * 2)).toBeLessThanOrEqual(2);
    } finally {
      pdf.close();
    }
  });

  it("explains files it cannot open", async () => {
    await expect(openDrawing(new TextEncoder().encode("not a pdf"))).rejects.toMatchObject({ code: "not_pdf" });
  });

  it("refuses to draw after closing", async () => {
    const pdf = await openDrawing(sample());
    pdf.close();
    await expect(pdf.pixels(0, 72)).rejects.toThrow(/Try again/);
  });
});
