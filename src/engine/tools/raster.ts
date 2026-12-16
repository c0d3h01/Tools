import { PDFDict, PDFName, PDFNumber, PDFOperator, PDFRawStream, degrees, type PDFDocument, type PDFPage } from "@cantoo/pdf-lib";
import { throwIfAborted } from "../errors";
import { displaySize } from "../pdf/geometry";
import { encryptionNote, openPdf, savePdf } from "../pdf/open";
import { canvasBytes, openDrawing } from "../pdf/draw";
import { file, named } from "../util/files";
import type { ToolContext, ToolRun } from "../types";

/*
 * Tools that rebuild pages as images: flatten (raster), PDF/A when fonts
 * are missing, and redaction. Page images replace the original page
 * content entirely, so nothing from the old content stream survives.
 */

type Paint = (ctx: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D, scale: number) => void;

/** Replaces each listed page with an image of itself, optionally painted on first. */
export async function rasterize(
  doc: PDFDocument,
  source: Uint8Array,
  password: unknown,
  pages: number[],
  dpi: number,
  ctx: ToolContext,
  paint?: (index: number) => Paint | undefined,
) {
  const pdf = await openDrawing(source, password);
  try {
    for (const [n, i] of pages.entries()) {
      throwIfAborted(ctx.signal);
      ctx.progress({ value: n / pages.length, label: `Rendering page ${i + 1}` });
      const { canvas, scale } = await pdf.draw(i, dpi);
      const g = canvas.getContext("2d") as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
      paint?.(i)?.(g, scale);
      const bytes = await canvasBytes(canvas, "image/jpeg", 0.9);
      replaceWithImage(doc, i, await doc.embedJpg(bytes));
    }
  } finally {
    pdf.close();
  }
}

/**
 * Rewrites a page in place as one image. The page object keeps its identity,
 * so bookmarks, links and named destinations that point at it still work and
 * do not keep the old content alive; everything that could carry the old
 * content (streams, resources, annotations, thumbnail) is dropped.
 */
function replaceWithImage(doc: PDFDocument, index: number, image: Awaited<ReturnType<PDFDocument["embedJpg"]>>) {
  const page: PDFPage = doc.getPage(index);
  const { width, height } = displaySize(page);
  const node = page.node;
  for (const key of ["Contents", "Annots", "Thumb", "PieceInfo", "Metadata", "B", "Group", "AA", "CropBox", "BleedBox", "TrimBox", "ArtBox", "UserUnit", "VP"]) {
    node.delete(PDFName.of(key));
  }
  node.set(PDFName.of("MediaBox"), doc.context.obj([0, 0, width, height]));
  node.set(PDFName.of("Resources"), doc.context.obj({}));
  page.setRotation(degrees(0));
  const name = node.newXObject("PageImage", image.ref);
  const ops = `q\n${width} 0 0 ${height} 0 0 cm\n${name.toString()} Do\nQ\n`;
  node.set(PDFName.of("Contents"), doc.context.register(doc.context.flateStream(ops)));
}

/* -------------------------------------------------------------- flatten */

export const flatten: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  if (options.mode === "raster") {
    const dpi = Number(options.dpi) || 200;
    await rasterize(doc, f!.bytes, options.password, doc.getPageIndices(), dpi, ctx);
    doc.catalog.delete(PDFName.of("AcroForm"));
    return {
      files: [file(named(f!.name, "flattened", "pdf"), await savePdf(doc), "pdf")],
      report: [
        { label: "Pages rasterised", value: `${doc.getPageCount()} at ${dpi} dpi` },
        { label: "Text", value: "No longer selectable — run OCR PDF to restore search", tone: "warn" },
      ],
    };
  }
  const form = doc.getForm();
  const fields = form.getFields().length;
  try {
    form.updateFieldAppearances();
  } catch {
    // Fields whose fonts cannot be embedded keep their existing appearance.
  }
  form.flatten({ updateFieldAppearances: false });
  // Bake remaining annotations (comments, stamps, highlights) that have appearance streams.
  let annots = 0;
  for (const page of doc.getPages()) annots += flattenAnnotations(doc, page);
  return {
    files: [file(named(f!.name, "flattened", "pdf"), await savePdf(doc), "pdf")],
    report: [
      { label: "Form fields flattened", value: String(fields) },
      { label: "Annotations baked in", value: String(annots) },
      ...encryptionNote(doc),
    ],
  };
};

/** Draws each annotation's normal appearance into the page and removes the annotation. Links are kept. */
function flattenAnnotations(doc: PDFDocument, page: PDFPage): number {
  const annots = page.node.Annots();
  if (!annots) return 0;
  const keep = [];
  let baked = 0;
  for (let i = 0; i < annots.size(); i++) {
    const ref = annots.get(i);
    const a = doc.context.lookup(ref);
    if (!(a instanceof PDFDict)) continue;
    const subtype = a.get(PDFName.of("Subtype"))?.toString();
    const flags = Number(a.get(PDFName.of("F"))?.toString() ?? 0);
    const ap = doc.context.lookup(a.get(PDFName.of("AP")));
    let normal = ap instanceof PDFDict ? doc.context.lookup(ap.get(PDFName.of("N"))) : undefined;
    if (normal instanceof PDFDict && !(normal instanceof PDFRawStream)) {
      const as = a.get(PDFName.of("AS"));
      normal = as ? doc.context.lookup(normal.get(as as PDFName)) : undefined;
    }
    const hidden = (flags & 2) !== 0;
    if (subtype === "/Link" || subtype === "/Popup" || !(normal instanceof PDFRawStream)) {
      if (subtype === "/Link") keep.push(ref);
      continue;
    }
    if (!hidden) {
      const rect = doc.context.lookup(a.get(PDFName.of("Rect")));
      const nums = rect && "asArray" in rect ? (rect as { asArray(): { toString(): string }[] }).asArray().map((n) => Number(n.toString())) : null;
      if (nums && nums.length === 4) {
        const [x1, y1, x2, y2] = nums as [number, number, number, number];
        const bbox = doc.context.lookup(normal.dict.get(PDFName.of("BBox")));
        const b = bbox && "asArray" in bbox ? (bbox as { asArray(): { toString(): string }[] }).asArray().map((n) => Number(n.toString())) : [0, 0, x2 - x1, y2 - y1];
        const bw = b[2]! - b[0]! || 1;
        const bh = b[3]! - b[1]! || 1;
        const xobj = page.node.newXObject("FlatAnnot", doc.context.getObjectRef(normal) ?? doc.context.register(normal));
        page.pushOperators(
          ...[
            { op: "q" },
            { op: "cm", args: [Math.abs(x2 - x1) / bw, 0, 0, Math.abs(y2 - y1) / bh, Math.min(x1, x2) - b[0]! * (Math.abs(x2 - x1) / bw), Math.min(y1, y2) - b[1]! * (Math.abs(y2 - y1) / bh)] },
            { op: "Do", args: [xobj] },
            { op: "Q" },
          ].map(toOperator),
        );
        baked++;
      }
    }
  }
  page.node.set(PDFName.of("Annots"), doc.context.obj(keep));
  return baked;
}

function toOperator(o: { op: string; args?: (number | PDFName)[] }) {
  return PDFOperator.of(o.op as never, (o.args ?? []).map((a) => (typeof a === "number" ? PDFNumber.of(a) : a)));
}

/* ----------------------------------------------------------------- PDF/A */

/** Lists fonts that are not embedded (no FontFile stream in their descriptor). */
export function unembeddedFonts(doc: PDFDocument): string[] {
  const missing = new Set<string>();
  const ctx = doc.context;
  for (const [, obj] of ctx.enumerateIndirectObjects()) {
    if (!(obj instanceof PDFDict) || obj.get(PDFName.of("Type"))?.toString() !== "/Font") continue;
    const subtype = obj.get(PDFName.of("Subtype"))?.toString();
    if (subtype === "/Type3") continue;
    let fontDict: PDFDict = obj;
    if (subtype === "/Type0") {
      const desc = ctx.lookup(obj.get(PDFName.of("DescendantFonts")));
      const first = desc && "get" in desc ? ctx.lookup((desc as { get(i: number): unknown }).get(0) as never) : undefined;
      if (first instanceof PDFDict) fontDict = first;
    }
    const descriptor = ctx.lookup(fontDict.get(PDFName.of("FontDescriptor")));
    const embedded = descriptor instanceof PDFDict && ["FontFile", "FontFile2", "FontFile3"].some((k) => descriptor.get(PDFName.of(k)));
    if (!embedded) missing.add((obj.get(PDFName.of("BaseFont"))?.toString() ?? "unknown").replace(/^\//, ""));
  }
  return [...missing];
}

export const pdfa: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  const conformance = (["1B", "2B", "3B"].includes(String(options.conformance)) ? options.conformance : "2B") as "1B" | "2B" | "3B";
  const mode = String(options.mode ?? "auto");
  const missing = unembeddedFonts(doc);
  const report = [];
  const rasterise = mode === "rasterize" || (mode === "auto" && missing.length > 0);
  if (rasterise) {
    await rasterize(doc, f!.bytes, options.password, doc.getPageIndices(), 300, ctx);
    report.push({ label: "Pages", value: `Rendered at 300 dpi${missing.length ? ` because ${missing.length} font(s) were not embedded` : ""}`, tone: "warn" as const });
  } else if (missing.length) {
    report.push({ label: "Not embedded", value: missing.slice(0, 6).join(", ") + (missing.length > 6 ? ` +${missing.length - 6} more` : ""), tone: "bad" as const });
  } else report.push({ label: "Fonts", value: "All embedded — text kept", tone: "good" as const });
  // PDF/A forbids encryption, JavaScript and embedded actions that run on open.
  doc.catalog.delete(PDFName.of("OpenAction"));
  doc.catalog.delete(PDFName.of("AA"));
  const names = doc.catalog.lookup(PDFName.of("Names"));
  if (names instanceof PDFDict) names.delete(PDFName.of("JavaScript"));
  if (conformance === "1B") {
    // PDF/A-1 has no transparency; soft masks and blend groups are dropped by rasterising.
    report.push({ label: "Note", value: "PDF/A-1b forbids transparency; use 2b if the source has transparent objects" });
  }
  doc.convertToPDFA({ conformance });
  const bytes = await doc.save({ useObjectStreams: conformance !== "1B" });
  return {
    files: [file(named(f!.name, `pdfa-${conformance.toLowerCase()}`, "pdf"), bytes, "pdf")],
    report: [{ label: "Conformance", value: `PDF/A-${conformance.toLowerCase()}`, tone: "good" }, ...report, { label: "Validate", value: "Check critical archives with veraPDF" }],
  };
};

