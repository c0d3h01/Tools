import { describe, expect, it } from "vitest";
import { readDocx } from "~/engine/office/docx";
import { readPptx } from "~/engine/office/pptx";
import { columnName, columnIndex, formatValue, readCsv, readXlsx } from "~/engine/office/xlsx";
import { columnGroups, excelToPdf, powerpointToPdf, wordToPdf } from "~/engine/tools/office";
import { ctx, fixture, load, pageTexts, pdfOf, zipOf } from "./helpers";

function xlsx(): Uint8Array {
  const ns = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"';
  return zipOf({
    "_rels/.rels": `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    "xl/workbook.xml": `<workbook ${ns}><sheets><sheet name="Budget" sheetId="1" r:id="rId1"/><sheet name="Secret" sheetId="2" state="hidden" r:id="rId2"/></sheets></workbook>`,
    "xl/_rels/workbook.xml.rels":
      `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>`,
    "xl/sharedStrings.xml": `<sst ${ns}><si><t>Item</t></si><si><t>Cost</t></si><si><r><t>Paper</t></r><r><t> stock</t></r></si><si><t>Date</t></si></sst>`,
    "xl/styles.xml": `<styleSheet ${ns}><numFmts><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="14"/><xf numFmtId="9"/></cellXfs></styleSheet>`,
    "xl/worksheets/sheet1.xml":
      `<worksheet ${ns}><sheetData><row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="s"><v>1</v></c><c r="D2" t="s"><v>3</v></c></row><row r="3"><c r="B3" t="s"><v>2</v></c><c r="C3" s="1"><v>1234.5</v></c><c r="D3" s="2"><v>45658</v></c><c r="E3" s="3"><v>0.25</v></c></row></sheetData></worksheet>`,
    "xl/worksheets/sheet2.xml": `<worksheet ${ns}><sheetData/></worksheet>`,
  });
}

describe("xlsx", () => {
  it("names and indexes columns", () => {
    expect(columnName(0)).toBe("A");
    expect(columnName(27)).toBe("AB");
    expect(columnIndex("AB12")).toBe(27);
  });
  it("formats numbers like Excel", () => {
    expect(formatValue(1234.5, "#,##0.00")).toBe("1,234.50");
    expect(formatValue(0.256, "0.0%")).toBe("25.6%");
    expect(formatValue(45658, "yyyy-mm-dd")).toBe("2025-01-01");
    expect(formatValue(0.1 + 0.2, "General")).toBe("0.3");
    expect(formatValue(-5, "#,##0;(#,##0)")).toBe("(5)");
  });
  it("reads visible sheets, trims edges and formats cells", () => {
    const [sheet, ...rest] = readXlsx(xlsx());
    expect(rest).toHaveLength(0);
    expect(sheet!.rows).toEqual([
      ["Item", "Cost", "Date", ""],
      ["Paper stock", "1,234.50", "2025-01-01", "25%"],
    ]);
    expect(sheet!.numeric.slice(0, 3)).toEqual([false, true, true]);
  });
  it("parses CSV with quotes and detects delimiters", () => {
    const [s] = readCsv('name;note\n"Smith, J";"said ""hi"""\n');
    expect(s!.rows).toEqual([["name", "note"], ["Smith, J", 'said "hi"']]);
  });
  it("groups wide sheets into page-width chunks", () => {
    expect(columnGroups([10, 10, 10, 0, 10], 120)).toEqual([[0, 1], [2, 4]]);
  });
  it("converts a workbook to PDF", async () => {
    const out = await excelToPdf([{ name: "budget.xlsx", type: "", bytes: xlsx() }], { paper: "a4", landscape: true, gridlines: true }, ctx());
    const text = (await pageTexts(pdfOf(out).bytes)).join(" ");
    expect(text).toContain("Paper stock");
    expect(text).toContain("1,234.50");
  });
});

describe("docx", () => {
  it("reads headings, lists, page breaks and page size", () => {
    const d = readDocx(fixture("sample.docx").bytes);
    expect(d.page?.width).toBeCloseTo(595.3, 0);
    expect(d.blocks.filter((b) => b.kind === "pagebreak")).toHaveLength(1);
    const first = d.blocks[0];
    expect(first?.kind === "para" && first.spans[0]!.text).toBe("Tools Field Notes");
  });
  it("converts to a two-page PDF with selectable text", async () => {
    const out = await wordToPdf([fixture("sample.docx")], { paper: "auto" }, ctx());
    const texts = await pageTexts(pdfOf(out).bytes);
    expect(texts).toHaveLength(2);
    expect(texts[0]).toContain("Overview");
    expect(texts[1]).toContain("Second page");
  });
});

describe("pptx", () => {
  it("reads slide size and positioned text", () => {
    const p = readPptx(fixture("sample.pptx").bytes);
    expect(p.slides).toHaveLength(2);
    expect(p.width).toBeCloseTo(960);
    const t = p.slides[0]!.shapes.find((s) => s.kind === "text");
    expect(t && t.kind === "text" && t.paragraphs[0]!.spans[0]!.text).toBe("Tools in three minutes");
  });
  it("converts to one page per slide", async () => {
    const out = await powerpointToPdf([fixture("sample.pptx")], {}, ctx());
    const doc = await load(pdfOf(out).bytes);
    expect(doc.getPageCount()).toBe(2);
    expect(doc.getPage(0).getWidth()).toBeCloseTo(960);
    expect((await pageTexts(pdfOf(out).bytes))[0]).toContain("Choose a tool");
  });
});
