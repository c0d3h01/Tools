// Loads the built module and calls through it, as the site does.
// Build them first: npm run core:build
import assert from "node:assert/strict";
import { existsSync, readdirSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { CoreError, call, createCore, init } from "../js/tools-core.js";

const wasm = new URL("../modules/tools-core.wasm", import.meta.url);
const pdfWasm = new URL("../modules/tools-core-pdf.wasm", import.meta.url);
const ocrWasm = new URL("../modules/tools-core-ocr.wasm", import.meta.url);

test("loads and answers", async () => {
  await init(await readFile(wasm));
  assert.match(call("version"), /^\d+\.\d+\.\d+$/);
});

test("loads from a response, streaming when the type allows it", async () => {
  const bytes = await readFile(wasm);
  for (const type of ["application/wasm", "application/octet-stream"]) {
    const core = createCore();
    await core.init(new Response(bytes, { headers: { "content-type": type } }));
    assert.equal(core.ready(), true);
  }
  const core = createCore();
  await assert.rejects(core.init(new Response("", { status: 404 })), /404/);
  // A failed load can be tried again.
  await core.init(bytes);
  assert.equal(core.ready(), true);
});

test("reports errors with a kind", async () => {
  await init(await readFile(wasm));
  assert.throws(() => call("no.such.op"), (e) => e instanceof CoreError && e.kind === "unknown_operation");
});

test("Files & data operations", async () => {
  await init(await readFile(wasm));
  assert.equal(call("base64.encode", { bytes: new TextEncoder().encode("hello") }), "aGVsbG8=");
  assert.equal(call("json.format", { text: '{"a":1}', minify: true }).text, '{"a":1}');
  assert.equal(call("json.toCsv", { text: '[{"a":1}]', bom: false }).csv, "a\r\n1\r\n");
  assert.throws(() => call("json.format", { text: "{" }), (e) => e.kind === "json_syntax" && e.details.line === 1);
});

test("pixel work on a large image survives memory growth", async () => {
  await init(await readFile(wasm));
  const width = 1200, height = 900;
  const data = new Uint8Array(width * height * 4).fill(200);
  const out = call("image.resize", { width, height, data, toWidth: 300, toHeight: 225 });
  assert.equal(out.data.length, 300 * 225 * 4);
  assert.ok(out.data.every((v) => v === 200));
});

test("byte strings of every size come back whole", async () => {
  await init(await readFile(wasm));
  // Answers switch from inline bytes to an address at 1024.
  const sizes = [0, 1, 1023, 1024, 1025, 300_000];
  const entries = sizes.map((n) => ({ name: `${n}.bin`, bytes: new Uint8Array(n).map((_, i) => (i * 31 + n) & 255), level: n % 2 ? 6 : 0 }));
  const files = call("zip.extract", { bytes: call("zip.build", { entries }) });
  assert.deepEqual(files.map((f) => f.bytes), entries.map((e) => e.bytes));
  // The caller's copy must not change when the module reuses its memory.
  const kept = files.at(-1).bytes.slice();
  call("zip.build", { entries });
  assert.deepEqual(files.at(-1).bytes, kept);
});

test("ZIP archives round-trip", async () => {
  await init(await readFile(wasm));
  const text = new TextEncoder().encode("hello ".repeat(50));
  const zip = call("zip.build", { entries: [{ name: "a.txt", bytes: text, level: 6 }, { name: "b.bin", bytes: new Uint8Array([1, 2, 3]), level: 0 }], time: [2026, 12, 16, 12, 0, 0] });
  assert.ok(zip.length < text.length);
  const files = call("zip.extract", { bytes: zip });
  assert.deepEqual(files.map((f) => f.path), ["a.txt", "b.bin"]);
  assert.deepEqual(files[0].bytes, text);
  assert.throws(() => call("zip.extract", { bytes: new Uint8Array([1, 2, 3]) }), (e) => e.kind === "zip_not_zip");
});

test("checksums match published vectors", async () => {
  await init(await readFile(wasm));
  const enc = (s) => new TextEncoder().encode(s);
  assert.equal(call("hash.digest", { algo: "crc32", bytes: enc("123456789") }), "cbf43926");
  assert.equal(call("hash.digest", { algo: "md5", bytes: enc("") }), "d41d8cd98f00b204e9800998ecf8427e");
  assert.equal(
    call("hash.digest", { algo: "sha512", bytes: enc("abc") }),
    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
  );
});

test("QR codes encode with a quiet zone", async () => {
  await init(await readFile(wasm));
  const qr = call("qr.encode", { text: "https://example.com", ecc: "M", margin: 2 });
  assert.equal(qr.modules.length, qr.size * qr.size);
  assert.equal(qr.size, 17 + 4 * qr.version + 4);
  assert.equal(qr.modules[0], 0);
  assert.equal(qr.modules[2 * qr.size + 2], 1);
  assert.throws(() => call("qr.encode", { text: "a".repeat(3000), ecc: "H" }), (e) => e.kind === "qr_too_long");
});

test("PNG encodes losslessly or to a palette", async () => {
  await init(await readFile(wasm));
  const data = new Uint8Array(8 * 8 * 4).map((_, i) => (i % 4 === 3 ? 255 : (i * 7) & 255));
  const png = call("png.encode", { width: 8, height: 8, data });
  assert.deepEqual([...png.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  const small = call("png.encode", { width: 8, height: 8, data, colors: 2 });
  assert.ok(small.length <= png.length);
  assert.throws(() => call("tiff.decode", { bytes: new Uint8Array([1, 2, 3]) }), (e) => e.kind === "unsupported");
});

/** A one-page PDF, 100 × 50 points, with a red square at (10, 10). */
function redSquarePdf() {
  const content = "1 0 0 rg 10 10 20 20 re f";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 50] /Contents 4 0 R >>",
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
  ];
  let out = "%PDF-1.7\n";
  const offsets = [];
  objects.forEach((body, i) => {
    offsets.push(out.length);
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return new TextEncoder().encode(out);
}

test("PDF pages draw to pixels", async () => {
  const pdf = createCore();
  await pdf.init(await readFile(pdfWasm));
  const { handle, pages } = pdf.call("pdf.open", { bytes: redSquarePdf() });
  assert.equal(pages, 1);
  assert.deepEqual(pdf.call("pdf.pageSize", { handle, page: 0 }), { width: 100, height: 50 });
  const img = pdf.call("pdf.render", { handle, page: 0, scale: 2 });
  assert.equal(img.width, 200);
  assert.equal(img.height, 100);
  const px = (x, y) => [...img.data.subarray((y * 200 + x) * 4, (y * 200 + x) * 4 + 4)];
  assert.deepEqual(px(40, 60), [255, 0, 0, 255]);
  assert.deepEqual(px(150, 20), [255, 255, 255, 255]);
  assert.equal(pdf.call("pdf.close", { handle }), true);
  assert.throws(() => pdf.call("pdf.render", { handle, page: 0 }), (e) => e.kind === "pdf_closed");
  assert.throws(() => pdf.call("pdf.open", { bytes: new Uint8Array([1, 2, 3]) }), (e) => e.kind === "pdf_not_pdf");
});

test("each module holds only its own operations", async () => {
  await init(await readFile(wasm));
  const pdf = createCore();
  await pdf.init(await readFile(pdfWasm));
  assert.throws(() => call("pdf.open", { bytes: new Uint8Array() }), (e) => e.kind === "unknown_operation");
  assert.throws(() => pdf.call("zip.extract", { bytes: new Uint8Array() }), (e) => e.kind === "unknown_operation");
  assert.equal(pdf.call("version"), call("version"));
  const ocr = createCore();
  await ocr.init(await readFile(ocrWasm));
  assert.throws(() => call("ocr.load", { bytes: new Uint8Array() }), (e) => e.kind === "unknown_operation");
  assert.throws(() => ocr.call("pdf.open", { bytes: new Uint8Array() }), (e) => e.kind === "unknown_operation");
  assert.equal(ocr.call("version"), call("version"));
});

test("OCR refuses a file that is not a language file", async () => {
  const ocr = createCore();
  await ocr.init(await readFile(ocrWasm));
  assert.throws(() => ocr.call("ocr.load", { bytes: new TextEncoder().encode("not a language file") }), (e) => e.kind === "ocr_bad_language");
  const page = { handle: 12345, width: 1, height: 1, data: new Uint8Array(4) };
  assert.throws(() => ocr.call("ocr.recognize", page), (e) => e.kind === "ocr_closed");
});

/** Characters to insert, delete or change to turn `a` into `b`. */
function editDistance(a, b) {
  let row = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    row = next;
  }
  return row[b.length];
}

/** Reads a binary PGM (P5) into RGBA, as a canvas would hold it. */
function readPgm(bytes) {
  const header = new TextDecoder().decode(bytes.subarray(0, 32)).match(/^P5\s+(\d+)\s+(\d+)\s+255\s/);
  const [, w, h] = header.map(Number);
  const grey = bytes.subarray(header[0].length);
  const data = new Uint8Array(w * h * 4);
  for (let i = 0; i < w * h; i++) data.set([grey[i], grey[i], grey[i], 255], i * 4);
  return { width: w, height: h, data };
}

// The language files are several megabytes, so they are not in the
// repository. `npm run vendor` copies them into public/vendor/ocr, and CI
// fetches English into TOOLS_OCR_TESSDATA; without either this test is
// skipped.
const vendor = fileURLToPath(new URL("../../public/vendor", import.meta.url));
const ocrFolder = existsSync(vendor) && readdirSync(vendor).find((name) => name.startsWith("ocr."));
const tessdata = process.env.TOOLS_OCR_TESSDATA ?? (ocrFolder ? join(vendor, ocrFolder) : undefined);
test("OCR reads a page with the English language file", { skip: !tessdata && "run npm run vendor, or set TOOLS_OCR_TESSDATA" }, async () => {
  const ocr = createCore();
  await ocr.init(await readFile(ocrWasm));
  let started = performance.now();
  const { handle } = ocr.call("ocr.load", { bytes: await readFile(join(tessdata, "eng.traineddata.gz")) });
  const loaded = performance.now() - started;
  const image = readPgm(await readFile(new URL("data/ocr-sample.pgm", import.meta.url)));
  started = performance.now();
  const page = ocr.call("ocr.recognize", { handle, ...image });
  console.log(`OCR in WebAssembly: language file ${loaded.toFixed(0)} ms, page ${(performance.now() - started).toFixed(0)} ms`);
  const expected = "Tools reads text on the device.\nThe quick brown fox jumps over 13 lazy dogs.";
  const errors = editDistance(page.text.trim(), expected);
  assert.ok(errors <= 1, `${errors} character errors in ${JSON.stringify(page.text)}`);
  const lines = page.blocks.flatMap((b) => b.paragraphs.flatMap((p) => p.lines));
  assert.equal(lines.length, 2);
  const first = lines[0].words[0];
  assert.equal(first.text, "Tools");
  assert.ok(first.bbox.x0 >= 15 && first.bbox.x0 <= 25 && first.bbox.y0 >= 15 && first.bbox.y1 <= 60, JSON.stringify(first.bbox));
  assert.ok(first.confidence > 80, `confidence ${first.confidence}`);
  assert.ok(lines[0].baseline.y0 > first.bbox.y0 && lines[0].baseline.y0 <= first.bbox.y1 + 1);
  assert.equal(ocr.call("ocr.close", { handle }), true);
  assert.throws(() => ocr.call("ocr.recognize", { handle, ...image }), (e) => e.kind === "ocr_closed");
});
