import { describe, expect, it } from "vitest";
import { readOutline } from "~/engine/pdf/outline";
import { booklet, bookletOrder, crop, extractPages, merge, nUp, removePages, rotate, split } from "~/engine/tools/organize";
import { asInput, ctx, fixture, load, pageTexts, pdfOf, unzipOf } from "./helpers";

const sample = () => fixture("sample.pdf");

describe("organize tools", () => {
  it("merges with a bookmark per file", async () => {
    const r = await merge([sample(), sample()], { addBookmarks: true }, ctx());
    const doc = await load(pdfOf(r).bytes);
    expect(doc.getPageCount()).toBe(8);
    const marks = readOutline(doc);
    expect(marks.map((m) => m.pageIndex)).toEqual([0, 4]);
    expect(marks[0]!.title).toBe("sample");
  });

  it("splits by ranges into a zip", async () => {
    const r = await split([sample()], { mode: "ranges", ranges: "1-2, 4" }, ctx());
    const pdfs = r.files.filter((f) => f.name.endsWith(".pdf"));
    expect(pdfs).toHaveLength(2);
    expect((await load(pdfs[0]!.bytes)).getPageCount()).toBe(2);
    const zip = r.files.find((f) => f.name.endsWith(".zip"))!;
    expect(Object.keys(unzipOf(zip.bytes))).toHaveLength(2);
  });

  it("splits every N pages and by bookmarks", async () => {
    const every = await split([sample()], { mode: "every", every: 3 }, ctx());
    expect(every.files.filter((f) => f.name.endsWith(".pdf")).map((f) => f.name)).toEqual([
      "1-sample-pages-1-3.pdf",
      "2-sample-pages-4.pdf",
    ]);
    const merged = await merge([sample(), sample()], { addBookmarks: true }, ctx());
    const byMarks = await split([asInput(pdfOf(merged))], { mode: "bookmarks" }, ctx());
    expect(byMarks.files.filter((f) => f.name.endsWith(".pdf"))).toHaveLength(2);
  });

  it("removes and extracts pages in order", async () => {
    const removed = await removePages([sample()], { pages: "2-3" }, ctx());
    expect((await pageTexts(pdfOf(removed).bytes)).length).toBe(2);
    const original = await pageTexts(sample().bytes);
    const extracted = await extractPages([sample()], { pages: "4, 1" }, ctx());
    const texts = await pageTexts(pdfOf(extracted).bytes);
    expect(texts).toEqual([original[3], original[0]]);
    await expect(removePages([sample()], { pages: "1-4" }, ctx())).rejects.toThrow(/every page/);
  });

  it("rotates selected pages", async () => {
    const r = await rotate([sample()], { angle: 90, pages: "1" }, ctx());
    const doc = await load(pdfOf(r).bytes);
    expect(doc.getPage(0).getRotation().angle).toBe(90);
    expect(doc.getPage(1).getRotation().angle).toBe(0);
  });

  it("crops by margins inside the page box", async () => {
    const r = await crop([sample()], { top: 10, bottom: 10, left: 5, right: 5 }, ctx());
    const doc = await load(pdfOf(r).bytes);
    const media = doc.getPage(0).getMediaBox();
    const box = doc.getPage(0).getCropBox();
    expect(box.width).toBeCloseTo(media.width * 0.9, 1);
    expect(box.height).toBeCloseTo(media.height * 0.8, 1);
  });

  it("crops to a small region near one corner", async () => {
    const r = await crop([sample()], { top: 70, bottom: 10, left: 5, right: 65 }, ctx());
    const page = (await load(pdfOf(r).bytes)).getPage(0);
    expect(page.getCropBox().width).toBeCloseTo(page.getMediaBox().width * 0.3, 1);
    expect(page.getCropBox().height).toBeCloseTo(page.getMediaBox().height * 0.2, 1);
  });

  it("imposes n-up and booklet sheets", async () => {
    const r = await nUp([sample()], { perSheet: 4, paper: "A4P", margin: 10 }, ctx());
    expect((await load(pdfOf(r).bytes)).getPageCount()).toBe(1);
    const b = await booklet([sample()], { paper: "A4L", binding: "long" }, ctx());
    expect((await load(pdfOf(b).bytes)).getPageCount()).toBe(2);
    expect(bookletOrder(8)).toEqual([
      [7, 0, 1, 6],
      [5, 2, 3, 4],
    ]);
  });
});

describe("forms and bookmarks survive page copies", () => {
  const form = () => fixture("form.pdf");
  const fieldNames = async (bytes: Uint8Array) => (await load(bytes)).getForm().getFields().map((f) => f.getName());

  it("merge keeps every form field, renaming clashes so each copy keeps its own value", async () => {
    const source = await fieldNames(form().bytes);
    expect(source.length).toBeGreaterThan(0);
    const r = await merge([form(), { ...form(), name: "again.pdf" }], {}, ctx());
    const names = await fieldNames(pdfOf(r).bytes);
    expect(names).toHaveLength(source.length * 2);
    expect(new Set(names).size).toBe(names.length);
    expect(names).toEqual(expect.arrayContaining([...source, ...source.map((n) => `${n}_2`)]));
  });

  it("merged forms can still be filled", async () => {
    const r = await merge([form(), form()], {}, ctx());
    const doc = await load(pdfOf(r).bytes);
    const text = doc.getForm().getFields().find((f) => f.constructor.name === "PDFTextField")!;
    doc.getForm().getTextField(text.getName()).setText("Filled after merge");
    const again = await load(await doc.save());
    expect(again.getForm().getTextField(text.getName()).getText()).toBe("Filled after merge");
  });

  it("merge nests each file's own bookmarks under its file bookmark", async () => {
    const withMarks = pdfOf(await merge([sample(), sample()], {}, ctx()));
    const r = await merge([asInput(withMarks), sample()], {}, ctx());
    const doc = await load(pdfOf(r).bytes);
    const marks = readOutline(doc, { depth: 3 });
    expect(marks.map((m) => m.pageIndex)).toEqual([0, 8]);
    expect(marks[0]!.children?.map((m) => m.pageIndex)).toEqual([0, 4]);
  });

  it("extract keeps the fields and bookmarks of the pages it keeps", async () => {
    const merged = pdfOf(await merge([sample(), sample()], {}, ctx()));
    const r = await extractPages([asInput(merged)], { pages: "5-8" }, ctx());
    const doc = await load(pdfOf(r).bytes);
    expect(readOutline(doc).map((m) => [m.title, m.pageIndex])).toEqual([["sample", 0]]);
    const f = await extractPages([form()], { pages: "1" }, ctx());
    expect(await fieldNames(pdfOf(f).bytes)).toEqual(await fieldNames(form().bytes));
  });
});
