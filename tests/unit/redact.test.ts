import { inflateSync } from "node:zlib";
import { createCanvas } from "@napi-rs/canvas";
import { PDFArray, PDFDict, PDFDocument, PDFHexString, PDFName, PDFRawStream, PDFString, StandardFonts } from "@cantoo/pdf-lib";
import { beforeAll, describe, expect, it } from "vitest";
import { findMatches, redact } from "~/engine/tools/recognize";
import { ctx, pageTexts, pdfOf } from "./helpers";

// Node has no OffscreenCanvas; give the rasteriser one backed by @napi-rs/canvas.
beforeAll(() => {
  if (typeof globalThis.OffscreenCanvas !== "undefined") return;
  class NodeOffscreen {
    private c;
    constructor(w: number, h: number) {
      this.c = createCanvas(w, h);
    }
    get width() {
      return this.c.width;
    }
    get height() {
      return this.c.height;
    }
    getContext(kind: "2d") {
      return this.c.getContext(kind);
    }
    async convertToBlob({ type, quality }: { type?: string; quality?: number } = {}) {
      const buf = type === "image/png" ? await this.c.encode("png") : await this.c.encode("jpeg", Math.round((quality ?? 0.9) * 100));
      return new Blob([new Uint8Array(buf)], { type: type ?? "image/png" });
    }
  }
  (globalThis as Record<string, unknown>).OffscreenCanvas = NodeOffscreen;
});

const run = (text: string, x: number, y: number, size = 10) => ({ text, x, y, w: text.length * size * 0.5, size, font: "", bold: false, italic: false });

/** Every string and every inflated stream in the file, lower-cased, so leaks in unreachable objects show up too. */
async function rawText(bytes: Uint8Array): Promise<string> {
  const doc = await PDFDocument.load(bytes, { updateMetadata: false });
  const parts: string[] = [];
  for (const [, obj] of doc.context.enumerateIndirectObjects()) {
    if (obj instanceof PDFRawStream) {
      const filter = obj.dict.get(PDFName.of("Filter"))?.toString();
      if (filter === "/DCTDecode") continue;
      try {
        parts.push(Buffer.from(filter === "/FlateDecode" ? inflateSync(obj.contents) : obj.contents).toString("latin1"));
      } catch {
        parts.push(Buffer.from(obj.contents).toString("latin1"));
      }
    }
    parts.push(obj.toString());
  }
  return parts.join("\n").toLowerCase();
}

/** A two-page PDF where page 1 holds the secret, split into two text runs, and the secret also sits in metadata, a bookmark and an annotation. */
async function secretPdf() {
  const doc = await PDFDocument.create();
  const font = await doc.embedFont(StandardFonts.Helvetica);
  const p1 = doc.addPage([600, 800]);
  p1.drawText("Patient:", { x: 50, y: 700, size: 14, font });
  // "Johnson" drawn as two pieces, like a kerned or re-encoded word.
  p1.drawText("John", { x: 120, y: 700, size: 14, font });
  p1.drawText("son", { x: 120 + font.widthOfTextAtSize("John", 14), y: 700, size: 14, font });
  p1.drawText("Ward 7, bed 3", { x: 50, y: 680, size: 14, font });
  const p2 = doc.addPage([600, 800]);
  p2.drawText("Discharge summary follows.", { x: 50, y: 700, size: 14, font });
  doc.setAuthor("Dr Johnson");
  doc.setTitle("Notes");
  // A note on page 2 and a bookmark, both naming the patient.
  const annot = doc.context.obj({ Type: "Annot", Subtype: "Text", Rect: [10, 10, 30, 30], Contents: PDFString.of("Call Johnson") });
  p2.node.set(PDFName.of("Annots"), doc.context.obj([doc.context.register(annot)]));
  const outlineItem = doc.context.obj({ Title: PDFString.of("Johnson intake"), Dest: [p1.ref, PDFName.of("Fit")] });
  const itemRef = doc.context.register(outlineItem);
  const outlines = doc.context.obj({ Type: "Outlines", First: itemRef, Last: itemRef, Count: 1 });
  const outlinesRef = doc.context.register(outlines);
  outlineItem.set(PDFName.of("Parent"), outlinesRef);
  doc.catalog.set(PDFName.of("Outlines"), outlinesRef);
  return { name: "secret.pdf", type: "application/pdf", bytes: await doc.save({ useObjectStreams: false }) };
}

describe("redaction matching", () => {
  it("matches a word that is split across touching runs", () => {
    const page = { width: 600, height: 800, runs: [run("Jo", 50, 100), run("hn Smith", 60, 100)] };
    const m = findMatches(page, 0, ["John"], []);
    expect(m).toHaveLength(1);
    expect(m[0]!.boxes[0]!.x).toBeLessThanOrEqual(50);
  });

  it("matches runs on one line whose baselines jitter", () => {
    const page = { width: 600, height: 800, runs: [run("Jane", 50, 100.6), run("Doe", 80, 99.8)] };
    expect(findMatches(page, 0, ["Jane Doe"], [])).toHaveLength(1);
  });

  it("still separates words that have a real gap", () => {
    const page = { width: 600, height: 800, runs: [run("on", 50, 100), run("e", 80, 100)] };
    // "on" and "e" are far apart: two words, not "one".
    expect(findMatches(page, 0, ["one"], [])).toHaveLength(0);
    expect(findMatches(page, 0, ["on e"], [])).toHaveLength(1);
  });

  it("covers wide letters fully with proportional boxes", () => {
    // "WWii": uniform widths would give each letter 1/4 of the run; W is much wider than i.
    const r = { text: "WWii", x: 0, y: 100, w: 40, size: 12, font: "", bold: false, italic: false };
    const m = findMatches({ width: 600, height: 800, runs: [r] }, 0, ["WW"], []);
    const box = m[0]!.boxes[0]!;
    expect(box.x + box.w).toBeGreaterThan(30);
  });
});

describe("redact tool", () => {
  it("removes an email found by pattern from metadata too", async () => {
    const doc = await PDFDocument.create();
    const font = await doc.embedFont(StandardFonts.Helvetica);
    doc.addPage([400, 400]).drawText("Write to jane@example.com today", { x: 40, y: 300, size: 12, font });
    doc.setSubject("Contact jane@example.com");
    const result = await redact([{ name: "e.pdf", type: "application/pdf", bytes: await doc.save() }], { patterns: ["email"] }, ctx());
    const raw = await rawText(pdfOf(result).bytes);
    expect(raw).not.toContain("jane@example.com");
  });

  it("refuses to run with nothing to find", async () => {
    const input = await secretPdf();
    await expect(redact([input], { terms: "Zebra" }, ctx())).rejects.toThrow(/Nothing matched/);
  });

  it("removes the term everywhere, including split runs, metadata, bookmarks and notes", async () => {
    const input = await secretPdf();
    const result = await redact([input], { terms: "Johnson" }, ctx());
    const out = pdfOf(result);
    const texts = await pageTexts(out.bytes);
    expect(texts.join(" ").toLowerCase()).not.toContain("johnson");
    expect(texts[1]).toContain("Discharge summary");
    const raw = await rawText(out.bytes);
    expect(raw).not.toContain("johnson");
    expect(raw).not.toContain("(john)");
    const doc = await PDFDocument.load(out.bytes);
    expect(doc.getAuthor() ?? "").not.toMatch(/johnson/i);
    expect(doc.getAuthor()).toBe("Dr [redacted]");
    // The bookmark survives, renamed, and still points at the rebuilt first page.
    const outline = doc.catalog.lookup(PDFName.of("Outlines"), PDFDict);
    const item = outline.lookup(PDFName.of("First"), PDFDict);
    expect(item.lookup(PDFName.of("Title"), PDFHexString).decodeText()).toBe("[redacted] intake");
    expect(item.lookup(PDFName.of("Dest"), PDFArray).get(0)).toEqual(doc.getPage(0).ref);
    // The note on page 2 that named the patient is gone.
    expect(doc.getPage(1).node.Annots()?.size() ?? 0).toBe(0);
    // The word is painted over: the middle of "Johnson" renders black.
    const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
    const task = pdfjs.getDocument({ data: new Uint8Array(out.bytes), verbosity: 0 });
    const page = await (await task.promise).getPage(1);
    const viewport = page.getViewport({ scale: 1 });
    const canvas = createCanvas(viewport.width, viewport.height);
    await page.render({ canvas: canvas as never, canvasContext: canvas.getContext("2d") as never, viewport }).promise;
    const [r, g, b] = canvas.getContext("2d").getImageData(150, 800 - 700 - 4, 1, 1).data;
    expect(r! + g! + b!).toBeLessThan(60);
    await task.destroy();
    expect((result.report ?? []).some((r) => /verified/i.test(r.label + r.value))).toBe(true);
  });

  it("hides what is under a drawn area, and the copies a page can keep of it", async () => {
    const doc = await PDFDocument.create();
    const font = await doc.embedFont(StandardFonts.Helvetica);
    const p1 = doc.addPage([400, 400]);
    p1.drawText("Salary 48213", { x: 40, y: 300, size: 12, font });
    const field = doc.getForm().createTextField("salary");
    field.setText("Bonus 9917");
    field.addToPage(p1, { x: 40, y: 200, width: 120, height: 20 });
    doc.addPage([400, 400]).drawText("Page two stays", { x: 40, y: 300, size: 12, font });
    const element = doc.context.register(doc.context.obj({ Type: "StructElem", S: "P", ActualText: PDFString.of("Salary 48213") }));
    doc.catalog.set(PDFName.of("StructTreeRoot"), doc.context.register(doc.context.obj({ Type: "StructTreeRoot", K: [element] })));
    const input = { name: "pay.pdf", type: "application/pdf", bytes: await doc.save() };

    const result = await redact([input], { areas: [{ page: 0, x: 0.05, y: 0.2, width: 0.5, height: 0.35 }] }, ctx());
    const out = pdfOf(result);
    expect(await pageTexts(out.bytes)).toEqual(["", "Page two stays"]);
    const raw = await rawText(out.bytes);
    for (const secret of ["48213", "9917"]) {
      expect(raw).not.toContain(secret);
      expect(raw).not.toContain(Buffer.from(secret).toString("hex"));
      // Text strings can also be stored as UTF-16.
      expect(raw).not.toContain([...secret].map((c) => `00${c.charCodeAt(0).toString(16)}`).join(""));
    }
    // The first page is one picture, black where the area was and white outside it.
    const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
    const task = pdfjs.getDocument({ data: new Uint8Array(out.bytes), verbosity: 0 });
    const page = await (await task.promise).getPage(1);
    const viewport = page.getViewport({ scale: 1 });
    const canvas = createCanvas(viewport.width, viewport.height);
    await page.render({ canvas: canvas as never, canvasContext: canvas.getContext("2d") as never, viewport }).promise;
    const sum = (x: number, y: number) => canvas.getContext("2d").getImageData(x, y, 1, 1).data.slice(0, 3).reduce((a, b) => a + b, 0);
    expect(sum(60, 97)).toBeLessThan(60);
    expect(sum(300, 97)).toBeGreaterThan(700);
    await task.destroy();
  });

  it("stops when an area doesn't fit the document, instead of leaving it out", async () => {
    const input = await secretPdf();
    for (const area of [{ page: 9, x: 0, y: 0, width: 1, height: 1 }, { page: 0, x: 0, y: 0, width: Number.NaN, height: 1 }]) {
      await expect(redact([input], { terms: "Johnson", areas: [area] }, ctx())).rejects.toThrow(/draw them again/);
    }
    await expect(redact([input], {}, ctx())).rejects.toThrow(/Draw over/);
  });
});
