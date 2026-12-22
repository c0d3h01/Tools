import { readFileSync } from "node:fs";
import { PDFDocument } from "@cantoo/pdf-lib";
import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import { setFontLoader } from "~/engine/fonts";
import { setPdfjs } from "~/engine/pdf/pdfjs";
import type { InputFile, OutputFile, ToolContext, ToolResult } from "~/engine/types";
import { vendorUrl } from "~/engine/vendored";
import { unzipBytes, zipBytes } from "~/engine/util/zip";

const root = new URL("../../", import.meta.url);

setPdfjs(async () => pdfjs as never, new URL("node_modules/pdfjs-dist/", root).pathname);

setFontLoader(async (file) => new Uint8Array(readFileSync(new URL(`public${vendorUrl(`fonts/${file}`)}`, root))));

export function fixture(name: string, type = "application/pdf"): InputFile {
  return { name, type, bytes: new Uint8Array(readFileSync(new URL(`testdata/${name}`, root))) };
}

export function asInput(out: OutputFile): InputFile {
  return { name: out.name, type: out.type, bytes: out.bytes };
}

export function ctx(assets: Record<string, InputFile> = {}): ToolContext {
  return { progress: () => {}, signal: new AbortController().signal, assets };
}

export function pdfOf(result: ToolResult, index = 0): OutputFile {
  const pdfs = result.files.filter((f) => f.name.endsWith(".pdf"));
  const f = pdfs[index];
  if (!f) throw new Error(`no PDF output #${index}: ${result.files.map((x) => x.name).join(", ")}`);
  return f;
}

export async function load(bytes: Uint8Array, password?: string) {
  return PDFDocument.load(bytes, password === undefined ? {} : { password });
}

/** Text of each page, via pdf.js. */
export async function pageTexts(bytes: Uint8Array, password?: string): Promise<string[]> {
  const task = pdfjs.getDocument({ data: new Uint8Array(bytes), password, verbosity: 0 });
  const doc = await task.promise;
  const out: string[] = [];
  for (let i = 1; i <= doc.numPages; i++) {
    const c = await (await doc.getPage(i)).getTextContent();
    out.push(c.items.map((it) => ("str" in it ? it.str : "")).join(" ").replace(/\s+/g, " ").trim());
  }
  await task.destroy();
  return out;
}

/** Builds a ZIP from text or bytes, deflating text, through the Rust core. */
export function zipOf(files: Record<string, string | Uint8Array>): Uint8Array {
  const utf8 = new TextEncoder();
  return zipBytes(Object.entries(files).map(([name, v]) => ({ name, bytes: typeof v === "string" ? utf8.encode(v) : v, level: typeof v === "string" ? 6 : 0 })));
}

/** A ZIP's files by path. */
export function unzipOf(bytes: Uint8Array): Record<string, Uint8Array> {
  return Object.fromEntries(unzipBytes(bytes).map((f) => [f.path, f.bytes]));
}
