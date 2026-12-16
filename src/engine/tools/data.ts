import { ToolError, invalid, throwIfAborted } from "../errors";
import { bundle, extOf, formatBytes, named, pct, sanitize, stem, textFile } from "../util/files";
import { HASH_HEX_LENGTH, HASH_LABEL, digestHex, parseExpected, type HashAlgo } from "../util/hash";
import { core, isCoreError, loadCore } from "../core";
import { MIME_BY_EXT, buildIco, contrastRatio, fromBase64, isDarker, sniffFile, toBase64 } from "../util/data";
import { decodeBitmap, encode } from "../util/image";
import { PRECOMPRESSED, unzipBytes, zipBytes, type ZipFile, type ZipInput } from "../util/zip";
import type { InputFile, OutputFile, ReportItem, ToolOptions, ToolRun } from "../types";

/*
 * Files & data tools: checksums, ZIP, Base64, JSON, CSV, QR codes and
 * favicons. All of them run in the tool worker; nothing is uploaded. Base64,
 * JSON, CSV, ICO, ZIP and QR work is done by Tools' Rust core.
 */

const utf8 = new TextEncoder();
const fromUtf8 = (b: Uint8Array) => new TextDecoder().decode(b).replace(/^﻿/, "");

/** The dropped file, or the pasted text as a file, so every tool takes either. */
function inputs(files: InputFile[], options: ToolOptions, pastedName: string): InputFile[] {
  if (files.length) return files;
  const text = String(options.text ?? "");
  if (!text.trim()) throw invalid("Choose a file or paste some text first.");
  return [{ name: pastedName, type: "text/plain", bytes: utf8.encode(text) }];
}

const out = (name: string, bytes: Uint8Array, type: string): OutputFile => ({ name, type, bytes });

/* ------------------------------------------------------------ hash */

export const hashFile: ToolRun = async (files, options, ctx) => {
  const list = inputs(files, options, "pasted-text.txt");
  const picked = (Array.isArray(options.algorithms) ? options.algorithms : ["sha256"]).filter((a): a is HashAlgo => a in HASH_LABEL);
  const algos: HashAlgo[] = picked.length ? picked : ["sha256"];
  const expectedRaw = String(options.expected ?? "").trim();
  const expected = expectedRaw ? parseExpected(expectedRaw) : null;
  if (expectedRaw && !expected) throw invalid("The checksum to compare isn't a hex value of a known length. Paste the MD5, SHA-1, SHA-256, SHA-384, SHA-512 or CRC32 value from the download page.");
  // Make sure the algorithm of the expected value is computed, even if it was not ticked.
  if (expected) {
    const match = (Object.keys(HASH_HEX_LENGTH) as HashAlgo[]).filter((a) => HASH_HEX_LENGTH[a] === expected.length);
    if (!match.some((a) => algos.includes(a))) algos.push(match[0]!);
  }

  const results: { name: string; size: number; hashes: Partial<Record<HashAlgo, string>> }[] = [];
  for (const [i, f] of list.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / list.length, label: `Hashing ${f.name}` });
    const hashes: Partial<Record<HashAlgo, string>> = {};
    for (const a of algos) hashes[a] = await digestHex(a, f.bytes);
    results.push({ name: f.name, size: f.bytes.length, hashes });
  }

  const report: ReportItem[] = [];
  if (expected) {
    const hit = results.find((r) => Object.values(r.hashes).includes(expected));
    report.push(
      hit
        ? { label: "Checksum", value: `Matches ${list.length > 1 ? hit.name : "this file"}`, tone: "good" }
        : { label: "Checksum", value: "Does not match. The file may be damaged, incomplete or a different version.", tone: "bad" },
    );
  }
  if (results.length > 1) {
    const first = algos[0]!;
    const same = results.every((r) => r.hashes[first] === results[0]!.hashes[first]);
    report.push({ label: "Files", value: same ? `All ${results.length} are identical` : "They are not all identical", tone: same ? "good" : "neutral" });
  }
  for (const r of results.slice(0, 12)) {
    for (const a of algos) report.push({ label: results.length > 1 ? `${HASH_LABEL[a]} · ${r.name}` : HASH_LABEL[a], value: r.hashes[a]!, copy: true });
  }

  // Lines in the format `sha256sum -c` and friends read back.
  const lines =
    algos.length === 1
      ? results.map((r) => `${r.hashes[algos[0]!]}  ${r.name}`)
      : results.flatMap((r) => algos.map((a) => `${HASH_LABEL[a].replace("-", "")} (${r.name}) = ${r.hashes[a]}`));
  const base = results.length === 1 ? named(results[0]!.name, algos.length === 1 ? algos[0]! : "checksums", "txt") : "checksums.txt";
  return { files: [textFile(base, lines.join("\n") + "\n")], report };
};

/* ------------------------------------------------------------ zip */

export const zipFiles: ToolRun = async (files, options, ctx) => {
  if (!files.length) throw invalid("Choose at least one file to put in the ZIP.");
  await loadCore();
  const level = ({ store: 0, normal: 6, max: 9 } as const)[String(options.level ?? "normal") as "store" | "normal" | "max"] ?? 6;
  const entries: ZipInput[] = [];
  const seen = new Map<string, number>();
  let before = 0;
  for (const f of files) {
    throwIfAborted(ctx.signal);
    let name = sanitize(f.name.split(/[\\/]/).pop() || "file") || "file";
    const n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    if (n) name = name.replace(/(\.[^.]+)?$/, `-${n + 1}$1`);
    entries.push({ name, bytes: f.bytes, level: level && PRECOMPRESSED.test(name) && level < 9 ? 0 : level });
    before += f.bytes.length;
  }
  ctx.progress({ label: "Compressing" });
  const bytes = zipBytes(entries);
  const zipName = `${sanitize(String(options.name ?? "").replace(/\.zip$/i, "")) || (files.length === 1 ? stem(files[0]!.name) : "files")}.zip`;
  return {
    files: [out(zipName, bytes, "application/zip")],
    report: [
      { label: "Files", value: String(files.length) },
      { label: "Before", value: formatBytes(before) },
      { label: "ZIP", value: `${formatBytes(bytes.length)} (${pct(before, bytes.length)})`, tone: bytes.length < before ? "good" : "neutral" },
    ],
  };
};

const MAX_ENTRIES = 2000;
const MAX_UNZIPPED = 1024 * 1024 * 1024;

function unzipError(e: unknown): never {
  if (isCoreError(e, "zip_too_many")) throw new ToolError("too_large", `This ZIP holds more than ${MAX_ENTRIES} files. Extract it with your computer's own archive tool.`);
  if (isCoreError(e, "zip_too_large")) throw new ToolError("too_large", `This ZIP unpacks to more than ${formatBytes(MAX_UNZIPPED)}, too much for a browser tab. Extract it with your computer's own archive tool.`);
  if (isCoreError(e, "zip_encrypted") || isCoreError(e, "zip_unsupported")) {
    throw new ToolError("unsupported", "This ZIP is password-protected or uses a compression method browsers can't read. Extract it with your computer's own archive tool.");
  }
  if (e instanceof ToolError) throw e;
  throw new ToolError("damaged", "This ZIP is damaged or incomplete. Download it again and retry.");
}

export const unzipFile: ToolRun = async ([f], _options, ctx) => {
  const zip = f!;
  if (!(zip.bytes[0] === 0x50 && zip.bytes[1] === 0x4b)) throw invalid(`“${zip.name}” is not a ZIP file. Choose a .zip archive.`);
  await loadCore();
  let entries: ZipFile[];
  try {
    entries = unzipBytes(zip.bytes, { maxFiles: MAX_ENTRIES, maxTotal: MAX_UNZIPPED, skipJunk: true });
  } catch (e) {
    unzipError(e);
  }
  throwIfAborted(ctx.signal);
  const seen = new Map<string, number>();
  const result: OutputFile[] = entries.map(({ path, bytes }) => {
    let name = sanitize(path.split("/").pop() || "file") || "file";
    const n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    if (n) name = name.replace(/(\.[^.]+)?$/, `-${n + 1}$1`);
    return out(name, bytes, MIME_BY_EXT[extOf(name)] ?? "application/octet-stream");
  });
  if (!result.length) throw new ToolError("empty", "This ZIP has no files in it, only folders.");
  const folders = new Set(entries.map((x) => x.path.split("/").slice(0, -1).join("/")).filter(Boolean));
  return {
    files: result,
    report: [
      { label: "Files", value: String(result.length) },
      { label: "Unpacked size", value: formatBytes(result.reduce((n, x) => n + x.bytes.length, 0)) },
      ...(folders.size ? [{ label: "Folders", value: `${folders.size}; files are listed without their folder` }] : []),
    ],
  };
};

/* ------------------------------------------------------------ base64 */

export const base64: ToolRun = async (files, options) => {
  await loadCore();
  const mode = String(options.mode ?? "encode");
  if (mode === "decode") {
    const [src] = inputs(files, options, "pasted.txt");
    let decoded;
    try {
      decoded = fromBase64(fromUtf8(src!.bytes));
    } catch (e) {
      if (!isCoreError(e, "base64_character") && !isCoreError(e, "base64_short")) throw e;
      const where = e.details.position;
      throw invalid(typeof where === "number" ? `This isn't Base64: character ${where} is not allowed. Remove anything that isn't part of the encoded text and try again.` : "This isn't Base64, or it is cut short. Paste the whole encoded text and try again.");
    }
    const kind = sniffFile(decoded.bytes, decoded.mime);
    const name = `${src!.name === "pasted.txt" ? "decoded" : stem(src!.name).replace(/-base64$/, "")}.${kind.ext}`;
    return {
      files: [out(name, decoded.bytes, kind.mime)],
      report: [
        { label: "Decoded", value: formatBytes(decoded.bytes.length) },
        { label: "Looks like", value: kind.ext === "bin" ? "Binary data" : kind.ext.toUpperCase() },
      ],
    };
  }
  const [src] = inputs(files, options, "pasted.txt");
  const mime = files.length ? src!.type || sniffFile(src!.bytes).mime : "text/plain;charset=utf-8";
  const body = toBase64(src!.bytes, options.wrap ? 76 : 0);
  const text = options.dataUri ? `data:${mime.replace(/;charset=utf-8$/, "")};base64,${body.replace(/\n/g, "")}` : body;
  const report: ReportItem[] = [
    { label: "Original", value: formatBytes(src!.bytes.length) },
    { label: "Encoded", value: `${formatBytes(text.length)} (${text.length.toLocaleString("en")} characters)` },
  ];
  if (text.length <= 4000) report.push({ label: options.dataUri ? "Data URI" : "Base64", value: text, copy: true });
  return { files: [textFile(named(src!.name === "pasted.txt" ? "text" : src!.name, "base64", "txt"), text)], report };
};

/* ------------------------------------------------------------ JSON */

type Formatted = { text: string; values: number; depth: number };
type CsvAsJson = { json: string; rows: number; columns: number; delimiter: string };
type JsonAsCsv = { csv: string; rows: number; columns: number };

/** Turns the core's syntax error into words, or passes any other error on. */
function jsonError(e: unknown, name: string): never {
  if (!isCoreError(e, "json_syntax")) throw e;
  const { line, column, reason } = e.details;
  const where = typeof line === "number" && line ? ` on line ${line}, column ${column}` : "";
  throw invalid(`${name} isn't valid JSON: ${String(reason)}${where}. Fix that spot and try again.`);
}

export const formatJson: ToolRun = async (files, options) => {
  await loadCore();
  const [src] = inputs(files, options, "pasted.json");
  const raw = fromUtf8(src!.bytes);
  if (!raw.trim()) throw invalid("This file is empty. Choose a JSON file or paste JSON.");
  const minify = String(options.mode ?? "pretty") === "minify";
  let r: Formatted;
  try {
    r = core<Formatted>("json.format", { text: raw, sortKeys: Boolean(options.sortKeys), minify, indent: String(options.indent ?? "2") });
  } catch (e) {
    jsonError(e, files.length ? `“${src!.name}”` : "The pasted text");
  }
  const base = src!.name === "pasted.json" ? "data" : src!.name;
  return {
    files: [textFile(named(base, minify ? "min" : "formatted", "json"), r.text, "json")],
    report: [
      { label: "JSON", value: "Valid", tone: "good" },
      { label: "Size", value: `${formatBytes(src!.bytes.length)} → ${formatBytes(utf8.encode(r.text).length)}` },
      { label: "Values", value: r.values.toLocaleString("en") },
      { label: "Nesting depth", value: String(r.depth) },
    ],
  };
};

/* ------------------------------------------------------------ CSV and JSON */

export const csvToJson: ToolRun = async (files, options) => {
  await loadCore();
  const [src] = inputs(files, options, "pasted.csv");
  let r: CsvAsJson;
  try {
    r = core<CsvAsJson>("csv.toJson", { text: fromUtf8(src!.bytes), delimiter: String(options.delimiter ?? "auto"), header: options.header !== false, types: options.types !== false });
  } catch (e) {
    if (!isCoreError(e, "csv_empty")) throw e;
    throw invalid("There are no rows in this file. Choose a CSV with at least one line.");
  }
  const base = src!.name === "pasted.csv" ? "data" : src!.name;
  return {
    files: [textFile(named(base, "", "json"), r.json, "json")],
    report: [
      { label: "Rows", value: r.rows.toLocaleString("en") },
      { label: "Columns", value: String(r.columns) },
      { label: "Separator", value: { ",": "Comma", ";": "Semicolon", "\t": "Tab", "|": "Pipe" }[r.delimiter] ?? r.delimiter },
    ],
  };
};

export const jsonToCsv: ToolRun = async (files, options) => {
  await loadCore();
  const [src] = inputs(files, options, "pasted.json");
  let r: JsonAsCsv;
  try {
    // A byte-order mark lets Excel open accented and non-Latin text correctly.
    r = core<JsonAsCsv>("json.toCsv", { text: fromUtf8(src!.bytes), delimiter: String(options.delimiter ?? ","), bom: options.bom !== false });
  } catch (e) {
    if (isCoreError(e, "json_no_records")) throw invalid("There is no list of records in this JSON. It needs an array, such as [{\"name\": \"Ada\"}, …].");
    jsonError(e, files.length ? `“${src!.name}”` : "The pasted text");
  }
  const base = src!.name === "pasted.json" ? "data" : src!.name;
  return {
    files: [textFile(named(base, "", "csv"), r.csv, "csv")],
    report: [
      { label: "Rows", value: r.rows.toLocaleString("en") },
      { label: "Columns", value: String(r.columns) },
    ],
  };
};

/* ------------------------------------------------------------ QR code */

export function qrSvg(modules: boolean[][], fg: string, bg: string, scale = 10): string {
  const n = modules.length;
  let path = "";
  modules.forEach((row, y) => {
    let x = 0;
    while (x < n) {
      if (!row[x]) {
        x++;
        continue;
      }
      const start = x;
      while (x < n && row[x]) x++;
      path += `M${start} ${y}h${x - start}v1h${start - x}z`;
    }
  });
  const size = n * scale;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${n} ${n}" width="${size}" height="${size}" shape-rendering="crispEdges"><rect width="${n}" height="${n}" fill="${bg}"/><path fill="${fg}" d="${path}"/></svg>\n`;
}

/** Encodes `text` as a QR code: rows of modules, quiet zone included. */
export function qrModules(text: string, ecc: "L" | "M" | "Q" | "H", margin: number): { version: number; modules: boolean[][] } {
  let qr: { version: number; size: number; modules: Uint8Array };
  try {
    qr = core("qr.encode", { text, ecc, margin });
  } catch (e) {
    if (isCoreError(e, "qr_too_long")) throw invalid("This is too long for one QR code. Shorten the text or link, or choose a lower error correction level.");
    throw e;
  }
  const modules = Array.from({ length: qr.size }, (_, y) => Array.from(qr.modules.subarray(y * qr.size, (y + 1) * qr.size), (m) => m === 1));
  return { version: qr.version, modules };
}

const HEX = /^#[0-9a-f]{6}$/i;

export const qrCode: ToolRun = async (_files, options) => {
  const text = String(options.text ?? "");
  if (!text.trim()) throw invalid("Type the text or link the QR code should hold.");
  const fg = HEX.test(String(options.foreground)) ? String(options.foreground) : "#000000";
  const bg = HEX.test(String(options.background)) ? String(options.background) : "#ffffff";
  const ecc = (["L", "M", "Q", "H"] as const).find((l) => l === options.ecc) ?? "M";
  const qr = qrModules(text, ecc, Math.min(8, Math.max(0, Number(options.margin ?? 4)) || 0));
  const modules = qr.modules;
  const n = modules.length;
  const target = Math.min(4096, Math.max(128, Number(options.size) || 1024));
  const scale = Math.max(1, Math.floor(target / n));
  const canvas = new OffscreenCanvas(n * scale, n * scale);
  const g = canvas.getContext("2d")!;
  g.fillStyle = bg;
  g.fillRect(0, 0, canvas.width, canvas.height);
  g.fillStyle = fg;
  modules.forEach((row, y) => row.forEach((on, x) => on && g.fillRect(x * scale, y * scale, scale, scale)));
  const png = await encode(canvas, "image/png");
  const base = /^https?:\/\//i.test(text.trim()) ? (() => {
    try {
      return `qr-${new URL(text.trim()).hostname.replace(/^www\./, "")}`;
    } catch {
      return "qr-code";
    }
  })() : "qr-code";
  const ratio = contrastRatio(fg, bg);
  const report: ReportItem[] = [
    { label: "QR version", value: String(qr.version) },
    { label: "Image", value: `${canvas.width} × ${canvas.height} px` },
  ];
  if (!isDarker(fg, bg)) report.push({ label: "Colours", value: "Light code on a dark background: many phone cameras can't read it. Use a dark colour on a light one.", tone: "warn" });
  else if (ratio < 4) report.push({ label: "Colours", value: "Low contrast. Some scanners may struggle; darken the code or lighten the background.", tone: "warn" });
  return {
    files: bundle([out(`${sanitize(base)}.png`, png, "image/png"), out(`${sanitize(base)}.svg`, utf8.encode(qrSvg(modules, fg, bg)), "image/svg+xml")], `${sanitize(base)}.zip`),
    report,
  };
};

/* ------------------------------------------------------------ favicon */

const ICO_SIZES = [16, 32, 48];
const PNG_SIZES: [number, string][] = [
  [180, "apple-touch-icon.png"],
  [192, "icon-192.png"],
  [512, "icon-512.png"],
];

async function drawIcon(master: OffscreenCanvas, size: number): Promise<Uint8Array> {
  // Halve in steps so small sizes stay sharp instead of aliasing.
  let src: OffscreenCanvas = master;
  while (src.width / 2 >= size * 1.5) {
    const half = new OffscreenCanvas(Math.round(src.width / 2), Math.round(src.height / 2));
    const hg = half.getContext("2d")!;
    hg.imageSmoothingQuality = "high";
    hg.drawImage(src, 0, 0, half.width, half.height);
    src = half;
  }
  const c = new OffscreenCanvas(size, size);
  const g = c.getContext("2d")!;
  g.imageSmoothingQuality = "high";
  g.drawImage(src, 0, 0, size, size);
  return encode(c, "image/png");
}

export const makeFavicon: ToolRun = async ([f], options, ctx) => {
  await loadCore();
  const bitmap = await decodeBitmap(f!.bytes, undefined, f!.name);
  const S = 1024;
  const master = new OffscreenCanvas(S, S);
  const g = master.getContext("2d")!;
  const bgMode = String(options.background ?? "transparent");
  if (bgMode !== "transparent") {
    g.fillStyle = bgMode === "white" ? "#ffffff" : HEX.test(String(options.color)) ? String(options.color) : "#ffffff";
    g.fillRect(0, 0, S, S);
  }
  const pad = (Math.min(30, Math.max(0, Number(options.padding ?? 0))) / 100) * S;
  const inner = S - pad * 2;
  const cover = String(options.fit ?? "contain") === "cover";
  const scale = (cover ? Math.max : Math.min)(inner / bitmap.width, inner / bitmap.height);
  const w = bitmap.width * scale,
    h = bitmap.height * scale;
  g.save();
  g.beginPath();
  g.rect(pad, pad, inner, inner);
  g.clip();
  g.imageSmoothingQuality = "high";
  g.drawImage(bitmap, (S - w) / 2, (S - h) / 2, w, h);
  g.restore();
  bitmap.close();

  const outputs: OutputFile[] = [];
  const ico: { size: number; png: Uint8Array }[] = [];
  for (const size of ICO_SIZES) {
    throwIfAborted(ctx.signal);
    ico.push({ size, png: await drawIcon(master, size) });
  }
  outputs.push(out("favicon.ico", buildIco(ico), "image/x-icon"));
  for (const [size, name] of PNG_SIZES) outputs.push(out(name, await drawIcon(master, size), "image/png"));
  const manifest = {
    icons: [
      { src: "/icon-192.png", sizes: "192x192", type: "image/png" },
      { src: "/icon-512.png", sizes: "512x512", type: "image/png" },
    ],
  };
  outputs.push(out("site.webmanifest", utf8.encode(JSON.stringify(manifest, null, 2) + "\n"), "application/manifest+json"));
  const html = ['<link rel="icon" href="/favicon.ico" sizes="48x48">', '<link rel="apple-touch-icon" href="/apple-touch-icon.png">', '<link rel="manifest" href="/site.webmanifest">'].join("\n");
  outputs.push(textFile("head-tags.html.txt", html + "\n"));
  return {
    files: bundle(outputs, "favicon.zip"),
    report: [
      { label: "favicon.ico", value: ICO_SIZES.map((s) => `${s} px`).join(", ") },
      { label: "PNG icons", value: PNG_SIZES.map(([s]) => `${s} px`).join(", ") },
      { label: "Add to your page's <head>", value: html, copy: true },
    ],
  };
};
