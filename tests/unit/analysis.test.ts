import { describe, expect, it } from "vitest";
import type { PageText } from "~/engine/pdf/pdfjs";
import { pdfa, flatten, unembeddedFonts } from "~/engine/tools/raster";
import { diffWords, findMatches } from "~/engine/tools/recognize";
import { structure } from "~/engine/text/structure";
import { ctx, fixture, load, pdfOf } from "./helpers";

const run = (text: string, x: number, y: number, size = 10) => ({ text, x, y, w: text.length * size * 0.5, size, font: "", bold: false, italic: false });

describe("redaction matching", () => {
  const page: PageText = {
    width: 600,
    height: 800,
    runs: [run("Contact Jane Doe at", 50, 100), run("jane.doe@example.com", 150, 100), run("Card 4111 1111 1111 1111 expires soon", 50, 120), run("Card 4111 1111 1111 1112 is invalid", 50, 140)],
  };
  it("finds terms case-insensitively, across runs, with boxes", () => {
    const m = findMatches(page, 0, ["jane doe"], []);
    expect(m).toHaveLength(1);
    // Box starts just after "Contact " (proportional widths, so not exactly 8 × 5 pt).
    expect(m[0]!.boxes[0]!.x).toBeGreaterThan(85);
    expect(m[0]!.boxes[0]!.x).toBeLessThan(90);
  });
  it("finds emails and only Luhn-valid card numbers", () => {
    const m = findMatches(page, 0, [], ["email", "card"]);
    expect(m.map((x) => x.kind)).toEqual(["email", "card"]);
    expect(m[1]!.text.replace(/\D/g, "")).toBe("4111111111111111");
  });
});

describe("diffWords", () => {
  it("reports insertions and deletions", () => {
    const d = diffWords("the quick brown fox".split(" "), "the slow brown fox jumps".split(" "));
    expect(d).toEqual([
      { op: "same", words: ["the"] },
      { op: "del", words: ["quick"] },
      { op: "add", words: ["slow"] },
      { op: "same", words: ["brown", "fox"] },
      { op: "add", words: ["jumps"] },
    ]);
  });
});

describe("structure", () => {
  it("detects headings, lists and paragraphs", () => {
    const page: PageText = {
      width: 600,
      height: 800,
      runs: [run("Annual Review", 50, 60, 22), run("Body text line one that wraps", 50, 100), run("onto a second line.", 50, 113), run("• First point", 50, 140), run("• Second point", 50, 153)],
    };
    const s = structure([page]);
    expect(s[0]).toEqual({ kind: "heading", level: 1, text: "Annual Review" });
    expect(s[1]).toEqual({ kind: "para", text: "Body text line one that wraps onto a second line." });
    expect(s[2]).toEqual({ kind: "list", ordered: false, items: ["First point", "Second point"] });
  });
});

describe("archival tools", () => {
  it("detects non-embedded standard fonts", async () => {
    const doc = await load(fixture("sample.pdf").bytes);
    expect(unembeddedFonts(doc).length).toBeGreaterThan(0);
  });
  it("writes PDF/A identification when keeping text", async () => {
    const out = await pdfa([fixture("sample.pdf")], { conformance: "2B", mode: "preserve" }, ctx());
    const bytes = pdfOf(out).bytes;
    const text = new TextDecoder("latin1").decode(bytes);
    expect(text).toContain("pdfaid:part");
    expect(out.report?.some((r) => r.label === "Not embedded")).toBe(true);
  });
  it("flattens form fields", async () => {
    const out = await flatten([fixture("form.pdf")], { mode: "forms" }, ctx());
    const doc = await load(pdfOf(out).bytes);
    expect(doc.getForm().getFields()).toHaveLength(0);
  });
});
