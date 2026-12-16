import { escapeXml } from "../util/xml";
import { zipBytes } from "../util/zip";
import { columnName } from "./xlsx";

/*
 * Minimal, valid Office Open XML writers. They produce files Word, Excel,
 * PowerPoint, LibreOffice, Google Docs and Pages open without repair.
 */

const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL = "http://schemas.openxmlformats.org/package/2006/relationships";

function zip(files: Record<string, string | Uint8Array>): Uint8Array {
  const utf8 = new TextEncoder();
  return zipBytes(Object.entries(files).map(([name, v]) => (typeof v === "string" ? { name, bytes: utf8.encode(v), level: 6 } : { name, bytes: v, level: 0 })));
}

function rels(list: { id: string; type: string; target: string }[]) {
  return `${XML}<Relationships xmlns="${PKG_REL}">${list.map((r) => `<Relationship Id="${r.id}" Type="${REL}/${r.type}" Target="${escapeXml(r.target)}"/>`).join("")}</Relationships>`;
}

function core(title: string) {
  const now = new Date().toISOString().replace(/\.\d+Z$/, "Z");
  return `${XML}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>${escapeXml(title)}</dc:title><dc:creator>Tools</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">${now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">${now}</dcterms:modified></cp:coreProperties>`;
}

const CORE_REL = { id: "rId2", type: "metadata/core-properties", target: "docProps/core.xml" };
const coreRelFix = (s: string) => s.replace(`${REL}/metadata/core-properties`, "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties");

/* ----------------------------------------------------------------- DOCX */

export type DocxBlock =
  | { kind: "heading"; level: 1 | 2 | 3; text: string }
  | { kind: "para"; text: string; bold?: boolean }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "pagebreak" }
  | { kind: "image"; bytes: Uint8Array; format: "png" | "jpg"; width: number; height: number };

const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"';

function run(text: string, bold = false) {
  return `<w:r>${bold ? "<w:rPr><w:b/></w:rPr>" : ""}<w:t xml:space="preserve">${escapeXml(text)}</w:t></w:r>`;
}

export function writeDocx(blocks: DocxBlock[], { title = "Document" } = {}): Uint8Array {
  const media: Record<string, Uint8Array> = {};
  const docRels = [
    { id: "rId1", type: "styles", target: "styles.xml" },
    { id: "rId2", type: "numbering", target: "numbering.xml" },
  ];
  let body = "";
  let imageN = 0;
  for (const b of blocks) {
    switch (b.kind) {
      case "heading":
        body += `<w:p><w:pPr><w:pStyle w:val="Heading${b.level}"/></w:pPr>${run(b.text)}</w:p>`;
        break;
      case "para":
        body += `<w:p>${run(b.text, b.bold)}</w:p>`;
        break;
      case "list":
        for (const item of b.items) body += `<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="${b.ordered ? 2 : 1}"/></w:numPr></w:pPr>${run(item)}</w:p>`;
        break;
      case "pagebreak":
        body += '<w:p><w:r><w:br w:type="page"/></w:r></w:p>';
        break;
      case "image": {
        imageN++;
        const id = `rIdImg${imageN}`;
        const name = `media/image${imageN}.${b.format === "png" ? "png" : "jpeg"}`;
        media[`word/${name}`] = b.bytes;
        docRels.push({ id, type: "image", target: name });
        // Fit within 6.27in (A4 text width), keeping aspect.
        const maxW = 6.27 * 914400;
        const cx = Math.round(Math.min(maxW, b.width * 12700));
        const cy = Math.round((cx / (b.width * 12700)) * b.height * 12700);
        body += `<w:p><w:r><w:drawing><wp:inline><wp:extent cx="${cx}" cy="${cy}"/><wp:docPr id="${imageN}" name="Page image ${imageN}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="${imageN}" name="image${imageN}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="${id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>`;
        break;
      }
    }
  }
  const document = `${XML}<w:document ${W}><w:body>${body || "<w:p/>"}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="709" w:footer="709" w:gutter="0"/></w:sectPr></w:body></w:document>`;
  const heading = (n: number, size: number) =>
    `<w:style w:type="paragraph" w:styleId="Heading${n}"><w:name w:val="heading ${n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="${n === 1 ? 360 : 240}" w:after="120"/><w:outlineLvl w:val="${n - 1}"/></w:pPr><w:rPr><w:b/><w:sz w:val="${size}"/></w:rPr></w:style>`;
  const styles = `${XML}<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="140" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>${heading(1, 36)}${heading(2, 28)}${heading(3, 24)}<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="60"/><w:ind w:left="720"/></w:pPr></w:style></w:styles>`;
  const lvl = (fmt: string, textVal: string) => `<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="${fmt}"/><w:lvlText w:val="${textVal}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>`;
  const numbering = `${XML}<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0">${lvl("bullet", "•")}</w:abstractNum><w:abstractNum w:abstractNumId="1">${lvl("decimal", "%1.")}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>`;
  const types = `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>`;
  return zip({
    "[Content_Types].xml": types,
    "_rels/.rels": coreRelFix(rels([{ id: "rId1", type: "officeDocument", target: "word/document.xml" }, CORE_REL])),
    "docProps/core.xml": core(title),
    "word/document.xml": document,
    "word/styles.xml": styles,
    "word/numbering.xml": numbering,
    "word/_rels/document.xml.rels": rels(docRels),
    ...media,
  });
}

/* ----------------------------------------------------------------- XLSX */

interface XlsxSheet {
  name: string;
  rows: string[][];
}

const NUMERIC = /^-?(\d{1,3}(,\d{3})+|\d+)(\.\d+)?$/;

/**
 * Reads a cell as a number when it clearly is one: 1,234.50, -12, (1,200)
 * for a negative amount, a leading or trailing currency sign, or a percentage.
 * Returns the value and whether it was a percentage, or null for text.
 */
export function parseNumber(text: string): { value: number; percent: boolean } | null {
  let t = text.trim().replace(/\u00a0/g, " ");
  if (!t || t.length > 32) return null;
  let negative = false;
  const paren = /^\((.*)\)$/.exec(t);
  if (paren) (negative = true), (t = paren[1]!.trim());
  if (/^[-−–]/.test(t)) (negative = !negative), (t = t.slice(1).trim());
  t = t.replace(/^[$€£¥₹]\s?/, "").replace(/\s?[$€£¥₹]$/, "");
  if (/^[-−–]/.test(t)) (negative = !negative), (t = t.slice(1).trim());
  const percent = t.endsWith("%");
  if (percent) t = t.slice(0, -1).trim();
  if (!NUMERIC.test(t)) return null;
  // Keep identifiers such as ZIP codes or account numbers with leading zeros as text.
  if (/^0\d/.test(t)) return null;
  const n = Number(t.replace(/,/g, "")) * (negative ? -1 : 1);
  if (!Number.isFinite(n)) return null;
  return { value: percent ? n / 100 : n, percent };
}

/** Writes cells as numbers when they look numeric, otherwise as inline strings. */
export function writeXlsx(sheets: XlsxSheet[], { title = "Workbook" } = {}): Uint8Array {
  const used = new Set<string>();
  const safeName = (n: string, i: number) => {
    let s = n.replace(/[\\/?*[\]:]/g, " ").trim().slice(0, 31) || `Sheet${i + 1}`;
    while (used.has(s.toLowerCase())) s = `${s.slice(0, 28)} ${i + 1}`;
    used.add(s.toLowerCase());
    return s;
  };
  const files: Record<string, string> = {};
  const wbSheets: string[] = [];
  const wbRels: { id: string; type: string; target: string }[] = [];
  sheets.forEach((sheet, i) => {
    const widths: number[] = [];
    const rowsXml = sheet.rows
      .map((row, r) => {
        const cells = row
          .map((v, c) => {
            widths[c] = Math.max(widths[c] ?? 8, Math.min(60, v.length + 2));
            if (!v) return "";
            const ref = `${columnName(c)}${r + 1}`;
            const t = v.trim();
            const num = parseNumber(t);
            if (num) return `<c r="${ref}"${num.percent ? ' s="2"' : ""}><v>${num.value}</v></c>`;
            return `<c r="${ref}" t="inlineStr"${r === 0 ? ' s="1"' : ""}><is><t xml:space="preserve">${escapeXml(v)}</t></is></c>`;
          })
          .join("");
        return `<row r="${r + 1}">${cells}</row>`;
      })
      .join("");
    const cols = widths.length ? `<cols>${widths.map((w, c) => `<col min="${c + 1}" max="${c + 1}" width="${w}" customWidth="1"/>`).join("")}</cols>` : "";
    files[`xl/worksheets/sheet${i + 1}.xml`] = `${XML}<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0">${sheet.rows.length > 1 ? '<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>' : ""}</sheetView></sheetViews>${cols}<sheetData>${rowsXml}</sheetData></worksheet>`;
    wbSheets.push(`<sheet name="${escapeXml(safeName(sheet.name, i))}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`);
    wbRels.push({ id: `rId${i + 1}`, type: "worksheet", target: `worksheets/sheet${i + 1}.xml` });
  });
  wbRels.push({ id: `rId${sheets.length + 1}`, type: "styles", target: "styles.xml" });
  const types = `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>${sheets.map((_, i) => `<Override PartName="/xl/worksheets/sheet${i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>`).join("")}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>`;
  return zip({
    "[Content_Types].xml": types,
    "_rels/.rels": coreRelFix(rels([{ id: "rId1", type: "officeDocument", target: "xl/workbook.xml" }, CORE_REL])),
    "docProps/core.xml": core(title),
    "xl/workbook.xml": `${XML}<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="${REL}"><sheets>${wbSheets.join("")}</sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": rels(wbRels),
    "xl/styles.xml": `${XML}<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>`,
    ...files,
  });
}

/* ----------------------------------------------------------------- PPTX */

interface PptxSlide {
  image: Uint8Array;
  format: "png" | "jpg";
  /** Alt text of the picture, for screen readers and search. */
  alt?: string;
  /** Speaker notes, one paragraph per line. */
  notes?: string;
  /** Page size in points; the picture keeps this shape, centred on the slide. */
  width?: number;
  height?: number;
}

/** Text placeholder for speaker notes, used by the notes master and every notes slide. */
function notesBody(id: number, paragraphs: string[], xfrm = "") {
  const ps = paragraphs.length ? paragraphs.map((t) => `<a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>${escapeXml(t)}</a:t></a:r></a:p>`).join("") : "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>";
  return `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="Notes Placeholder ${id}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr>${xfrm}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>${ps}</p:txBody></p:sp>`;
}

/** One picture per slide, sized to the first page; other page shapes are fitted without stretching. */
export function writePptx(slides: PptxSlide[], size: { width: number; height: number }, { title = "Presentation" } = {}): Uint8Array {
  const cx = Math.round(size.width * 12700);
  const cy = Math.round(size.height * 12700);
  const P = `xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="${REL}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"`;
  const files: Record<string, string | Uint8Array> = {};
  slides.forEach((s, i) => {
    const n = i + 1;
    const ext = s.format === "png" ? "png" : "jpeg";
    files[`ppt/media/slide${n}.${ext}`] = s.image;
    // Fit the page into the slide, keeping its proportions.
    const pw = s.width ?? size.width;
    const ph = s.height ?? size.height;
    const k = Math.min(size.width / pw, size.height / ph);
    const w = Math.round(pw * k * 12700);
    const h = Math.round(ph * k * 12700);
    const ox = Math.round((cx - w) / 2);
    const oy = Math.round((cy - h) / 2);
    const notes = (s.notes ?? "").split(/\n+/).map((t) => t.trim()).filter(Boolean);
    files[`ppt/slides/slide${n}.xml`] = `${XML}<p:sld ${P}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:pic><p:nvPicPr><p:cNvPr id="2" name="Page ${n}" descr="${escapeXml((s.alt ?? "").slice(0, 2000))}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="${ox}" y="${oy}"/><a:ext cx="${w}" cy="${h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`;
    files[`ppt/slides/_rels/slide${n}.xml.rels`] = rels([
      { id: "rId1", type: "slideLayout", target: "../slideLayouts/slideLayout1.xml" },
      { id: "rId2", type: "image", target: `../media/slide${n}.${ext}` },
      ...(notes.length ? [{ id: "rId3", type: "notesSlide", target: `../notesSlides/notesSlide${n}.xml` }] : []),
    ]);
    if (notes.length) {
      files[`ppt/notesSlides/notesSlide${n}.xml`] = `${XML}<p:notes ${P}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>${notesBody(2, notes)}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>`;
      files[`ppt/notesSlides/_rels/notesSlide${n}.xml.rels`] = rels([
        { id: "rId1", type: "notesMaster", target: "../notesMasters/notesMaster1.xml" },
        { id: "rId2", type: "slide", target: `../slides/slide${n}.xml` },
      ]);
    }
  });
  const theme = `${XML}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Tools"><a:themeElements><a:clrScheme name="Tools"><a:dk1><a:srgbClr val="101316"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F2937"/></a:dk2><a:lt2><a:srgbClr val="F3F4F6"/></a:lt2><a:accent1><a:srgbClr val="1F3FE6"/></a:accent1><a:accent2><a:srgbClr val="C2185B"/></a:accent2><a:accent3><a:srgbClr val="B2410F"/></a:accent3><a:accent4><a:srgbClr val="08756A"/></a:accent4><a:accent5><a:srgbClr val="7A5F00"/></a:accent5><a:accent6><a:srgbClr val="5B3DF0"/></a:accent6><a:hlink><a:srgbClr val="1F3FE6"/></a:hlink><a:folHlink><a:srgbClr val="5B3DF0"/></a:folHlink></a:clrScheme><a:fontScheme name="Tools"><a:majorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Tools"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`;
  const hasNotes = Object.keys(files).some((f) => f.startsWith("ppt/notesSlides/"));
  const notesRel = slides.length + 3;
  if (hasNotes) {
    files["ppt/notesMasters/notesMaster1.xml"] = `${XML}<p:notesMaster ${P}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>${notesBody(2, [], '<a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm>')}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:notesMaster>`;
    files["ppt/notesMasters/_rels/notesMaster1.xml.rels"] = rels([{ id: "rId1", type: "theme", target: "../theme/theme2.xml" }]);
    files["ppt/theme/theme2.xml"] = theme;
  }
  const emptyTree = '<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>';
  const types = `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>${slides.map((_, i) => `<Override PartName="/ppt/slides/slide${i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>`).join("")}${hasNotes ? `<Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/><Override PartName="/ppt/theme/theme2.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>${Object.keys(files).filter((f) => /^ppt\/notesSlides\/notesSlide\d+\.xml$/.test(f)).map((f) => `<Override PartName="/${f}" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>`).join("")}` : ""}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>`;
  return zip({
    "[Content_Types].xml": types,
    "_rels/.rels": coreRelFix(rels([{ id: "rId1", type: "officeDocument", target: "ppt/presentation.xml" }, CORE_REL])),
    "docProps/core.xml": core(title),
    "ppt/presentation.xml": `${XML}<p:presentation ${P}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>${hasNotes ? `<p:notesMasterIdLst><p:notesMasterId r:id="rId${notesRel}"/></p:notesMasterIdLst>` : ""}<p:sldIdLst>${slides.map((_, i) => `<p:sldId id="${256 + i}" r:id="rId${i + 3}"/>`).join("")}</p:sldIdLst><p:sldSz cx="${cx}" cy="${cy}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`,
    "ppt/_rels/presentation.xml.rels": rels([
      { id: "rId1", type: "slideMaster", target: "slideMasters/slideMaster1.xml" },
      { id: "rId2", type: "theme", target: "theme/theme1.xml" },
      ...slides.map((_, i) => ({ id: `rId${i + 3}`, type: "slide", target: `slides/slide${i + 1}.xml` })),
      ...(hasNotes ? [{ id: `rId${notesRel}`, type: "notesMaster", target: "notesMasters/notesMaster1.xml" }] : []),
    ]),
    "ppt/slideMasters/slideMaster1.xml": `${XML}<p:sldMaster ${P}>${emptyTree}<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>`,
    "ppt/slideMasters/_rels/slideMaster1.xml.rels": rels([
      { id: "rId1", type: "slideLayout", target: "../slideLayouts/slideLayout1.xml" },
      { id: "rId2", type: "theme", target: "../theme/theme1.xml" },
    ]),
    "ppt/slideLayouts/slideLayout1.xml": `${XML}<p:sldLayout ${P} type="blank">${emptyTree}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`,
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels": rels([{ id: "rId1", type: "slideMaster", target: "../slideMasters/slideMaster1.xml" }]),
    "ppt/theme/theme1.xml": theme,
    ...files,
  });
}
