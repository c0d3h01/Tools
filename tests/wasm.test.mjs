// Loads the built module and calls through it, as the site does.
// Build them first: node scripts/build-wasm.mjs
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { CoreError, call, createCore, init } from "../js/tools-core.js";

const wasm = new URL("../target/modules/tools-core.wasm", import.meta.url);
const pdfWasm = new URL("../target/modules/tools-core-pdf.wasm", import.meta.url);

test("loads and answers", async () => {
  await init(await readFile(wasm));
  assert.match(call("version"), /^\d+\.\d+\.\d+$/);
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
});
