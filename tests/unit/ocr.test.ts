import { createCanvas } from "@napi-rs/canvas";
import { describe, expect, it } from "vitest";
import { openDrawing } from "~/engine/pdf/draw";
import { openReader } from "~/engine/pdf/ocr";
import { supportsSimd, surerPage, type OcrPage } from "~/engine/pdf/ocr-engine";

/**
 * A one-page PDF with two lines of Helvetica text, which the core draws with
 * its Liberation fallback, as the OCR tool draws a scan.
 */
function textPage(): Uint8Array {
  const content = "BT /F1 20 Tf 24 72 Td (Invoice number 48213) Tj 0 -36 Td (Paid in full on 3 March) Tj ET";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 420 120] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
  ];
  let pdf = "%PDF-1.4\n";
  const offsets = objects.map((body, k) => {
    const at = pdf.length;
    pdf += `${k + 1} 0 obj\n${body}\nendobj\n`;
    return at;
  });
  const xref = pdf.length;
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const at of offsets) pdf += `${String(at).padStart(10, "0")} 00000 n \n`;
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return new TextEncoder().encode(pdf);
}

describe("two languages on one page", () => {
  it("keeps the surer reading of each word", async () => {
    const canvas = createCanvas(1400, 420);
    const g = canvas.getContext("2d");
    g.fillStyle = "#fff";
    g.fillRect(0, 0, 1400, 420);
    g.fillStyle = "#111";
    g.font = "56px sans-serif";
    g.fillText("Invoice number 48213", 60, 120);
    const image = () => ({ width: 1400, height: 420, data: new Uint8Array(g.getImageData(0, 0, 1400, 420).data) });
    const reader = await openReader("eng+hin", new AbortController().signal);
    try {
      expect((await reader.read(image())).text).toBe("Invoice number 48213\n");
    } finally {
      reader.close();
    }
  });

  it("chooses word by word, or by line when the words differ", () => {
    const box = { x0: 0, y0: 0, x1: 1, y1: 1 };
    const page = (...words: [string, number][]): OcrPage => {
      const confidence = words.reduce((n, w) => n + w[1], 0) / words.length;
      const line = { text: "", bbox: box, baseline: box, confidence, rtl: false, words: words.map(([text, c]) => ({ text, bbox: box, confidence: c, rtl: false })) };
      line.text = words.map((w) => w[0]).join(" ");
      return { width: 1, height: 1, text: `${line.text}\n`, confidence, blocks: [{ text: line.text, bbox: box, confidence, paragraphs: [{ text: line.text, bbox: box, confidence, lines: [line] }] }] };
    };
    expect(surerPage(page(["Total", 99], ["YTTdT", 40]), page(["109", 30], ["भुगतान", 90])).text).toBe("Total भुगतान\n");
    expect(surerPage(page(["Total", 60]), page(["To", 80], ["tal", 90])).text).toBe("To tal\n");
  });
});

describe("OCR in the core", () => {
  it("reads text with its words placed on the page", async () => {
    const drawing = await openDrawing(textPage());
    const reader = await openReader("eng", new AbortController().signal);
    try {
      const image = await drawing.pixels(0, 200);
      const scale = image.scale;
      const page = await reader.read(image);
      expect(page.text).toMatch(/Invoice number 48213\s+Paid in full on 3 March/);
      const lines = page.blocks.flatMap((b) => b.paragraphs.flatMap((p) => p.lines));
      expect(lines).toHaveLength(2);
      const first = lines[0]!.words[0]!;
      expect(first.text).toBe("Invoice");
      // "Invoice" starts 24 points from the left; its baseline is 48 points from the top.
      expect(Math.abs(first.bbox.x0 / scale - 24)).toBeLessThanOrEqual(2);
      expect(Math.abs(lines[0]!.baseline.y0 / scale - 48)).toBeLessThanOrEqual(2);
      expect(first.confidence).toBeGreaterThan(80);
    } finally {
      drawing.close();
      reader.close();
    }
  });

  it("says what to do when a language can't be loaded", async () => {
    const opening = openReader("xyz", new AbortController().signal);
    await expect(opening).rejects.toMatchObject({ code: "network" });
    await expect(opening).rejects.toThrow(/language data/);
  });
});

describe("supportsSimd", () => {
  it("finds WebAssembly SIMD in this runtime", () => {
    expect(supportsSimd()).toBe(true);
  });
});
