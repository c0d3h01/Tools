import { PDFDocument } from "@cantoo/pdf-lib";
import { post } from "../api";
import { ToolError, invalid } from "../errors";
import { Flow, para, type Block, type Paragraph, type Span, type TableCell } from "../layout/flow";
import { savePdf } from "../pdf/open";
import { MM, paperSize } from "../pdf/paper";
import { extOf, file, named, stem } from "../util/files";
import type { ToolRun } from "../types";

/*
 * HTML to PDF. A web address, or an HTML file with high fidelity on, is
 * rendered by Chrome on Cloudflare Browser Run; any other HTML file is
 * typeset on this device.
 */

export const htmlToPdf: ToolRun = async (files, options, ctx) => {
  const url = String(options.url ?? "").trim();
  const f = files[0];
  const common = { paper: options.paper ?? "a4", margin: options.margin ?? 12, scale: options.scale ?? 1, landscape: Boolean(options.landscape), background: options.background !== false };
  if (url || (f && options.fidelity)) {
    if (url && !/^https?:\/\//i.test(url)) throw invalid("Enter a full web address starting with https://");
    ctx.progress({ label: url ? "Rendering the page in Chrome on Cloudflare" : "Rendering your HTML in Chrome on Cloudflare" });
    const body = url ? { url, ...common } : { html: new TextDecoder().decode(f!.bytes), ...common };
    const res = await post("/render/pdf", body, ctx.signal);
    const bytes = new Uint8Array(await res.arrayBuffer());
    const name = url ? `${(new URL(url).hostname + new URL(url).pathname).replace(/[^\w.-]+/g, "-").replace(/-+$/, "") || "page"}.pdf` : named(f!.name, "", "pdf");
    const pages = (await PDFDocument.load(bytes, { updateMetadata: false })).getPageCount();
    return { files: [file(name, bytes, "pdf")], report: [{ label: "Pages", value: String(pages) }, { label: "Rendered by", value: "Cloudflare Browser Run (Chrome)" }] };
  }
  if (!f) throw invalid("Enter a web address or upload an HTML file.");
  if (typeof DOMParser === "undefined") throw new ToolError("unsupported", "Local HTML conversion needs a browser window.");
  ctx.progress({ label: "Typesetting HTML on this device" });
  const html = new TextDecoder().decode(f.bytes);
  const dom = new DOMParser().parseFromString(html, extOf(f.name) === "xhtml" ? "application/xhtml+xml" : "text/html");
  const blocks = htmlBlocks(dom.body);
  const [w, h] = paperSize(String(common.paper));
  const size: [number, number] = common.landscape ? [Math.max(w, h), Math.min(w, h)] : [Math.min(w, h), Math.max(w, h)];
  const doc = await PDFDocument.create();
  const flow = new Flow(doc, { size, margin: Number(common.margin) * MM });
  await flow.addAll(blocks.length ? blocks : [para(" ")]);
  doc.setTitle(dom.title || stem(f.name));
  return {
    files: [file(named(f.name, "", "pdf"), await savePdf(doc), "pdf")],
    report: [
      { label: "Pages", value: String(doc.getPageCount()) },
      { label: "Rendered by", value: "This device (text, headings, lists, tables, embedded images)" },
    ],
  };
};

/** Converts a DOM tree into Flow blocks (structure, inline emphasis, data-URL images). */
function htmlBlocks(root: Element): Block[] {
  const out: Block[] = [];
  const HEAD: Record<string, [number, 1 | 2 | 3]> = { H1: [22, 1], H2: [17, 2], H3: [14, 3], H4: [12, 3], H5: [11, 3], H6: [11, 3] };
  const inline = (node: Node, style: Partial<Span> = {}, acc: Span[] = []): Span[] => {
    for (const c of Array.from(node.childNodes)) {
      if (c.nodeType === 3) acc.push({ ...style, text: (c.textContent ?? "").replace(/\s+/g, " ") });
      else if (c.nodeType === 1) {
        const el = c as Element;
        const tag = el.tagName;
        if (tag === "BR") acc.push({ ...style, text: "\n" });
        else if (tag === "SCRIPT" || tag === "STYLE" || tag === "UL" || tag === "OL") continue;
        else
          inline(el, {
            ...style,
            ...(tag === "B" || tag === "STRONG" ? { bold: true } : {}),
            ...(tag === "I" || tag === "EM" ? { italic: true } : {}),
            ...(tag === "U" || tag === "A" ? { underline: true } : {}),
            ...(tag === "A" ? { color: [0.12, 0.25, 0.9] as [number, number, number] } : {}),
            ...(tag === "S" || tag === "DEL" ? { strike: true } : {}),
            ...(tag === "CODE" || tag === "KBD" ? { family: "mono" as const } : {}),
          }, acc);
      }
    }
    return acc;
  };
  const paraOf = (el: Element, extra: Partial<Paragraph> = {}, style: Partial<Span> = {}): Paragraph | null => {
    const spans = inline(el, style).filter((s) => s.text);
    if (!spans.some((s) => s.text.trim())) return null;
    if (spans[0]) spans[0].text = spans[0].text.replace(/^\s+/, "");
    return { kind: "para", spans, size: 11, lineHeight: 1.4, spaceAfter: 8, ...extra };
  };
  const walk = (el: Element, depth = 0) => {
    for (const c of Array.from(el.children)) {
      const tag = c.tagName;
      if (HEAD[tag]) {
        const [size, level] = HEAD[tag];
        const p = paraOf(c, { size, spaceBefore: level === 1 ? 10 : 8, spaceAfter: 6, keepWithNext: true, lineHeight: 1.2 }, { bold: true, size });
        if (p) out.push(p);
      } else if (tag === "P" || tag === "FIGCAPTION" || tag === "DT" || tag === "DD" || tag === "ADDRESS") {
        const p = paraOf(c, tag === "DD" ? { indent: 18 } : {}, tag === "DT" ? { bold: true } : {});
        if (p) out.push(p);
      } else if (tag === "UL" || tag === "OL") {
        let n = Number(c.getAttribute("start") ?? 1);
        for (const li of Array.from(c.children).filter((x) => x.tagName === "LI")) {
          const p = paraOf(li, { indent: 18 + depth * 16, marker: tag === "OL" ? `${n++}.` : "•", spaceAfter: 3 });
          if (p) out.push(p);
          for (const nested of Array.from(li.children).filter((x) => x.tagName === "UL" || x.tagName === "OL")) walk({ children: [nested] } as unknown as Element, depth + 1);
        }
        out.push(para("", { size: 4 }));
      } else if (tag === "PRE") {
        out.push({ kind: "para", spans: [{ text: c.textContent ?? "", family: "mono", size: 9 }], size: 9, lineHeight: 1.3, shading: [0.95, 0.96, 0.96], spaceAfter: 10 });
      } else if (tag === "BLOCKQUOTE") {
        const p = paraOf(c, { indent: 20 }, { italic: true, color: [0.3, 0.33, 0.35] });
        if (p) out.push(p);
      } else if (tag === "HR") out.push({ kind: "rule" });
      else if (tag === "IMG") {
        const src = c.getAttribute("src") ?? "";
        const m = /^data:image\/(png|jpe?g);base64,(.*)$/i.exec(src);
        if (m) {
          const bin = atob(m[2]!);
          const bytes = Uint8Array.from(bin, (ch) => ch.charCodeAt(0));
          const width = Number(c.getAttribute("width")) || undefined;
          out.push({ kind: "image", bytes, format: m[1]!.toLowerCase() === "png" ? "png" : "jpg", width: width ? width * 0.75 : undefined, align: "center" });
        }
      } else if (tag === "TABLE") {
        const rows: TableCell[][] = [];
        let headerRows = 0;
        for (const tr of Array.from(c.querySelectorAll("tr"))) {
          const cells = Array.from(tr.children).filter((x) => x.tagName === "TD" || x.tagName === "TH");
          if (cells.every((x) => x.tagName === "TH") && rows.length === headerRows) headerRows++;
          rows.push(
            cells.map((cell) => ({
              paragraphs: [paraOf(cell, { size: 9.5, spaceAfter: 0, lineHeight: 1.25 }, cell.tagName === "TH" ? { bold: true, size: 9.5 } : { size: 9.5 }) ?? para(" ", { size: 9.5 })],
              colspan: Number(cell.getAttribute("colspan") ?? 1) || 1,
              shading: cell.tagName === "TH" ? ([0.93, 0.94, 0.94] as [number, number, number]) : undefined,
            })),
          );
        }
        if (rows.length) out.push({ kind: "table", rows, headerRows, borders: true, padding: 4 });
      } else if (tag !== "SCRIPT" && tag !== "STYLE" && tag !== "NAV" && tag !== "NOSCRIPT" && tag !== "TEMPLATE") {
        // Containers: recurse, but catch loose text directly inside them.
        const hasBlocks = Array.from(c.children).some((x) => /^(P|H\d|UL|OL|TABLE|DIV|SECTION|ARTICLE|PRE|BLOCKQUOTE|IMG|FIGURE|HR|DL|MAIN|HEADER|FOOTER|ASIDE)$/.test(x.tagName));
        if (hasBlocks) walk(c, depth);
        else {
          const p = paraOf(c);
          if (p) out.push(p);
        }
      }
    }
  };
  walk(root);
  return out;
}
