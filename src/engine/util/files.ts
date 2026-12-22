import type { OutputFile } from "../types";
import { PRECOMPRESSED, zipBytes, type ZipInput } from "./zip";

export const MIME = {
  pdf: "application/pdf",
  zip: "application/zip",
  json: "application/json",
  txt: "text/plain;charset=utf-8",
  md: "text/markdown;charset=utf-8",
  csv: "text/csv;charset=utf-8",
  jpg: "image/jpeg",
  png: "image/png",
  webp: "image/webp",
  jp2: "image/jp2",
  docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  pptx: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  xlsx: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
} as const;

export function extOf(name: string): string {
  const m = /\.([a-z0-9]+)$/i.exec(name);
  return m ? m[1]!.toLowerCase() : "";
}

export function stem(name: string): string {
  const base = name.split(/[\\/]/).pop() || "document";
  const s = base.replace(/\.[a-z0-9]+$/i, "").trim();
  return sanitize(s) || "document";
}

/** Filesystem-safe name: no path separators, control characters or reserved punctuation. */
export function sanitize(name: string): string {
  return name
    .replace(/[\u0000-\u001f\u007f<>:"/\\|?*]+/g, "-")
    .replace(/\s+/g, " ")
    .replace(/^[.\s-]+|[.\s-]+$/g, "")
    .slice(0, 120);
}

export function named(base: string, suffix: string, ext: keyof typeof MIME): string {
  return `${stem(base)}${suffix ? `-${suffix}` : ""}.${ext === "jpg" ? "jpg" : ext}`;
}

export function file(name: string, bytes: Uint8Array, ext: keyof typeof MIME): OutputFile {
  return { name, type: MIME[ext], bytes };
}

export function textFile(name: string, text: string, ext: "txt" | "md" | "csv" | "json" = "txt"): OutputFile {
  return { name, type: MIME[ext], bytes: new TextEncoder().encode(text) };
}

/**
 * One CSV field. Text that a spreadsheet would run as a formula (starting with
 * = + - @ or a control character) is prefixed with an apostrophe, unless it is
 * a plain number such as -12.5, so opening an export never executes anything.
 */
export function csvCell(value: unknown, delimiter: unknown = ","): string {
  // Guard against `.map(csvCell)`, which passes the index here.
  const d = typeof delimiter === "string" && delimiter ? delimiter : ",";
  let s = Array.isArray(value) ? value.join("; ") : value === null || value === undefined ? "" : String(value);
  if (/^[=+\-@\t\r]/.test(s) && !/^[+-]?\d+(\.\d+)?$/.test(s.trim())) s = `'${s}`;
  return /["\n\r]/.test(s) || s.includes(d) ? `"${s.replace(/"/g, '""')}"` : s;
}

/** Bundles outputs into a ZIP when there is more than one; keeps names unique. */
export function bundle(files: OutputFile[], zipName: string): OutputFile[] {
  if (files.length <= 1) return files;
  const seen = new Map<string, number>();
  const entries: ZipInput[] = [];
  for (const f of files) {
    let name = f.name;
    const n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    if (n) name = name.replace(/(\.[^.]+)?$/, `-${n + 1}$1`);
    // Already-compressed formats are stored, everything else deflated.
    entries.push({ name, bytes: f.bytes, level: PRECOMPRESSED.test(name) ? 0 : 6 });
  }
  return [...files, { name: zipName, type: MIME.zip, bytes: zipBytes(entries), bundle: true }];
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function pct(before: number, after: number): string {
  if (!before) return "0%";
  const d = ((before - after) / before) * 100;
  return `${d >= 0 ? "−" : "+"}${Math.abs(d).toFixed(1)}%`;
}
