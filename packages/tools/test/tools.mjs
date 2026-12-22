/*
 * Runs every tool in Node through the package's public API and checks what
 * comes out. Usage: node tools.mjs [tool...]
 * `TOOLS_PACKAGE` says where to import the package from (default: this build),
 * so the same checks run against an installed copy.
 */
import assert from "node:assert/strict";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createCanvas, loadImage } from "@napi-rs/canvas";
import { PDFDocument } from "@cantoo/pdf-lib";

const { ToolError, listTools, runTool } = await import(process.env.TOOLS_PACKAGE ?? "../dist/node.js");
const data = (f) => join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "testdata", f);
const folder = await mkdtemp(join(tmpdir(), "tools-package-"));
const text = (f) => new TextDecoder().decode(f.bytes);
const pages = async (f, password) => (await PDFDocument.load(f.bytes, password ? { password } : {})).getPageCount();
const size = async (f) => {
  const i = await loadImage(Buffer.from(f.bytes));
  return [i.width, i.height];
};
const make = async (name, content) => (await writeFile(join(folder, name), content), join(folder, name));

/* A scan, and a photo with a border, as a person would have them. */
const page = createCanvas(1700, 2200);
const g = page.getContext("2d");
g.fillStyle = "#fff";
g.fillRect(0, 0, 1700, 2200);
g.fillStyle = "#111";
g.font = "bold 72px sans-serif";
g.fillText("Invoice number 48213", 160, 300);
const photo = createCanvas(800, 600);
const p = photo.getContext("2d");
p.fillStyle = "#fff";
p.fillRect(0, 0, 800, 600);
for (let i = 0; i < 300; i++) {
  p.fillStyle = `hsl(${(i * 37) % 360} 60% 45%)`;
  p.fillRect(100 + ((i * 97) % 560), 100 + ((i * 53) % 360), 40, 40);
}
const jpg = await make("photo.jpg", await photo.encode("jpeg", 95));
const pdf = data("sample.pdf");
const form = data("form.pdf");
const scan = (await runTool("jpg-to-pdf", { name: "scan.png", bytes: await page.encode("png") }, { dpi: 200 })).files[0];
const csv = await make("sample.csv", "Item,Qty\nPaper,10\nInk,2\n");
const total = await pages({ bytes: await readFile(pdf) });
const first = (r) => r.files[0];

const checks = {
  merge: async () => assert.equal(await pages(first(await runTool("merge", [pdf, form]))), total + (await pages({ bytes: await readFile(form) }))),
  split: async () => assert.equal((await runTool("split", pdf, { mode: "each" })).files.filter((f) => !f.bundle).length, total),
  "remove-pages": async () => assert.equal(await pages(first(await runTool("remove-pages", pdf, { pages: "2" }))), total - 1),
  "extract-pages": async () => assert.equal(await pages(first(await runTool("extract-pages", pdf, { pages: [3, 1] }))), 2),
  rotate: async () => assert.equal((await PDFDocument.load(first(await runTool("rotate", pdf, { angle: 90 })).bytes)).getPage(0).getRotation().angle, 90),
  crop: async () => assert.equal(await pages(first(await runTool("crop", pdf))), total),
  "n-up": async () => assert.equal(await pages(first(await runTool("n-up", pdf, { perSheet: 4 }))), Math.ceil(total / 4)),
  booklet: async () => assert.ok(await pages(first(await runTool("booklet", pdf)))),
  compress: async () => assert.ok(await pages(first(await runTool("compress", scan, { level: "extreme" })))),
  repair: async () => {
    const r = await runTool("repair", pdf);
    assert.ok(r.report.some((x) => /qpdf rewrote/.test(x.value)), JSON.stringify(r.report));
  },
  ocr: async () => assert.match(text((await runTool("ocr", scan, { alsoText: true })).files[1]), /invoice\s+number\s+48213/i),
  pdfa: async () => assert.ok(await pages(first(await runTool("pdfa", pdf)))),
  flatten: async () => assert.ok(await pages(first(await runTool("flatten", form, { mode: "raster" })))),
  "jpg-to-pdf": async () => assert.equal(await pages(first(await runTool("jpg-to-pdf", [jpg, data("sample-jpeg.tif")]))), 2),
  "scan-to-pdf": async () => assert.equal(await pages(first(await runTool("scan-to-pdf", jpg))), 1),
  "word-to-pdf": async () => assert.ok(await pages(first(await runTool("word-to-pdf", data("sample.docx"))))),
  "powerpoint-to-pdf": async () => assert.ok(await pages(first(await runTool("powerpoint-to-pdf", data("sample.pptx"))))),
  "excel-to-pdf": async () => assert.ok(await pages(first(await runTool("excel-to-pdf", csv)))),
  "html-to-pdf": async () => {
    const html = "<title>Résumé note</title><h1>Quarterly note</h1><p>Some <b>bold</b> text<ul><li>One<li>Two</ul><table><tr><th>A<th>B<tr><td>1<td>2</table>";
    const out = first(await runTool("html-to-pdf", { name: "note.html", bytes: new TextEncoder().encode(html) }));
    assert.equal((await PDFDocument.load(out.bytes)).getTitle(), "Résumé note");
    assert.match(text(first(await runTool("pdf-to-text", out))), /Quarterly note[\s\S]*bold[\s\S]*One[\s\S]*Two[\s\S]*A[\s\S]*B/);
  },
  "pdf-to-jpg": async () => {
    for (const format of ["jpg", "png", "webp"]) assert.ok((await size(first(await runTool("pdf-to-jpg", pdf, { format, pages: "1" }))))[0] > 500);
  },
  "pdf-to-word": async () => assert.match(first(await runTool("pdf-to-word", pdf)).name, /\.docx$/),
  "pdf-to-powerpoint": async () => assert.match(first(await runTool("pdf-to-powerpoint", pdf)).name, /\.pptx$/),
  "pdf-to-excel": async () => assert.match(first(await runTool("pdf-to-excel", pdf)).name, /\.xlsx$/),
  "pdf-to-text": async () => assert.match(text(first(await runTool("pdf-to-text", pdf))), /Quarterly Field Report/),
  "pdf-to-markdown": async () => assert.match(text(first(await runTool("pdf-to-markdown", pdf))), /^#+ .*Quarterly Field Report/m),
  "extract-images": async () => assert.deepEqual(await size(first(await runTool("extract-images", scan))), [1700, 2200]),
  "page-numbers": async () => assert.match(text(first(await runTool("pdf-to-text", first(await runTool("page-numbers", pdf, { format: "page-n-of-total" }))))), new RegExp(`Page 1 of ${total}`)),
  watermark: async () => {
    assert.match(text(first(await runTool("pdf-to-text", first(await runTool("watermark", pdf, { text: "DRAFT", rotation: 0 }))))), /DRAFT/);
    assert.ok(await pages(first(await runTool("watermark", pdf, { kind: "image", image: jpg }))));
  },
  metadata: async () => {
    const one = first(await runTool("metadata", pdf, { title: "First", author: "Ada" }));
    const two = await PDFDocument.load(first(await runTool("metadata", one, { title: "Second" })).bytes, { updateMetadata: false });
    assert.deepEqual([two.getTitle(), two.getAuthor()], ["Second", "Ada"]);
  },
  protect: async () => {
    const locked = first(await runTool("protect", pdf, { userPassword: "s3cret" }));
    await assert.rejects(runTool("pdf-to-text", locked), { code: "password_required" });
    assert.equal(await pages(locked, "s3cret"), total);
  },
  unlock: async () => assert.equal(await pages(first(await runTool("unlock", first(await runTool("protect", pdf, { userPassword: "s3cret" })), { password: "s3cret" }))), total),
  redact: async () => {
    const out = first(await runTool("redact", pdf, { terms: "Quarterly", areas: [{ page: total, x: 0, y: 0, width: 0.5, height: 0.5 }] }));
    const left = await runTool("pdf-to-text", out).then((r) => text(first(r)), (e) => e.code);
    assert.doesNotMatch(left, /Quarterly/);
    // The area was on the last page, so that page is a picture now and has no text.
    await assert.rejects(runTool("pdf-to-text", first(await runTool("extract-pages", out, { pages: String(total) }))), ToolError);
    await assert.rejects(runTool("redact", pdf, { areas: [{ page: 0, x: 0, y: 0, width: 1, height: 1 }] }), /page/);
  },
  compare: async () => assert.ok(await pages(first(await runTool("compare", [pdf, form])))),
  "fill-form": async () => {
    const fields = JSON.parse(text(first(await runTool("export-form", form)))).fields;
    const field = fields.find((f) => f.type === "text");
    const filled = first(await runTool("fill-form", form, { values: { [field.name]: "Ada" } }));
    assert.equal(JSON.parse(text(first(await runTool("export-form", filled)))).fields.find((f) => f.name === field.name).value, "Ada");
  },
  "export-form": async () => assert.match(text(first(await runTool("export-form", form, { format: "csv" }))), /^name,type/),
  "compress-image": async () => {
    assert.ok(first(await runTool("compress-image", jpg, { targetKB: 20 })).bytes.length <= 20 * 1024);
    assert.ok(first(await runTool("compress-image", jpg, { format: "webp" })).bytes.length < (await readFile(jpg)).length);
  },
  "resize-image": async () => {
    assert.deepEqual(await size(first(await runTool("resize-image", jpg, { mode: "pixels", width: 400 }))), [400, 300]);
    assert.deepEqual(await size(first(await runTool("resize-image", jpg, { mode: "pixels", height: 150 }))), [200, 150]);
  },
  "convert-image": async () => {
    for (const to of ["jpeg", "png", "webp"]) assert.deepEqual(await size(first(await runTool("convert-image", jpg, { to }))), [800, 600]);
  },
  "crop-image": async () => {
    assert.deepEqual(await size(first(await runTool("crop-image", jpg, { mode: "ratio", ratio: "1:1" }))), [600, 600]);
    assert.deepEqual(await size(first(await runTool("crop-image", jpg, { mode: "area", areas: [{ x: 10, y: 20, width: 300, height: 200 }] }))), [300, 200]);
    assert.ok((await size(first(await runTool("crop-image", jpg, { mode: "trim" }))))[0] < 700);
  },
  "rotate-image": async () => assert.deepEqual(await size(first(await runTool("rotate-image", jpg, { angle: 90 }))), [600, 800]),
  "clean-image": async () => assert.deepEqual(await size(first(await runTool("clean-image", jpg))), [800, 600]),
  "make-favicon": async () => assert.ok((await runTool("make-favicon", jpg)).files.some((f) => f.name === "favicon.ico")),
  "hash-file": async () => assert.match(text(first(await runTool("hash-file", [], { text: "abc" }))), /ba7816bf8f01cfea414140de5dae2223/),
  "zip-files": async () => assert.equal(first(await runTool("zip-files", [pdf, csv], { name: "both" })).name, "both.zip"),
  unzip: async () => assert.equal(text((await runTool("unzip", first(await runTool("zip-files", [csv])))).files[0]), await readFile(csv, "utf8")),
  base64: async () => assert.equal(text(first(await runTool("base64", [], { mode: "encode", text: "hello" }))).trim(), "aGVsbG8="),
  "format-json": async () => assert.equal(text(first(await runTool("format-json", [], { text: '{"b":1,"a":2}', mode: "minify", sortKeys: true }))).trim(), '{"a":2,"b":1}'),
  "csv-to-json": async () => assert.deepEqual(JSON.parse(text(first(await runTool("csv-to-json", csv)))), [{ Item: "Paper", Qty: 10 }, { Item: "Ink", Qty: 2 }]),
  "json-to-csv": async () => assert.match(text(first(await runTool("json-to-csv", [], { text: '[{"a":{"b":1}}]' }))), /a\.b/),
  "qr-code": async () => assert.deepEqual((await runTool("qr-code", [], { text: "https://example.com" })).files.filter((f) => !f.bundle).map((f) => f.type), ["image/png", "image/svg+xml"]),
};

/* Things callers get wrong, and what the package must leave alone. */
const rules = {
  "refuses an unknown option": () => assert.rejects(runTool("rotate", pdf, { degrees: 90 }), /no option `degrees`.*angle/),
  "refuses an option without effect": () => assert.rejects(runTool("resize-image", jpg, { width: 400 }), /`width` only has an effect when `mode` is “pixels”/),
  "refuses a value out of range": () => assert.rejects(runTool("rotate", pdf, { angle: 45 }), /one of: 90, 180, 270/),
  "asks for a missing option": () => assert.rejects(runTool("split", pdf), /needs `ranges`/),
  "refuses a form field that doesn't exist": () => assert.rejects(runTool("fill-form", form, { values: { nothing: "x" } }), /no field “nothing”. It has: /),
  "asks for a missing file": () => assert.rejects(runTool("merge", [pdf]), /at least 2 files/),
  "says when a path is wrong": () => assert.rejects(runTool("rotate", "missing.pdf"), /There is no file at missing\.pdf/),
  "can't send a page to a server": () => assert.rejects(runTool("html-to-pdf", csv, { url: "https://example.com" }), /no option `url`/),
  "stops when cancelled": () => assert.rejects(runTool("ocr", scan, {}, { signal: AbortSignal.abort() }), { code: "cancelled" }),
  "keeps the caller's bytes": async () => {
    const bytes = new Uint8Array(await readFile(pdf));
    await runTool("pdf-to-text", bytes);
    await runTool("rotate", bytes);
    assert.deepEqual(Buffer.from(bytes), await readFile(pdf));
  },
  "turns a phone photo upright": async () => {
    // The photo again, with an EXIF block that says "turned a quarter".
    const plain = await readFile(jpg);
    const exif = Buffer.from("ffe1002245786966000049492a0008000000010012010300010000000600000000000000", "hex");
    const turned = { name: "phone.jpg", bytes: new Uint8Array(Buffer.concat([plain.subarray(0, 2), exif, plain.subarray(2)])) };
    assert.deepEqual(await size(first(await runTool("convert-image", turned, { to: "png" }))), [600, 800]);
  },
  "adds nothing to the app's globals": () => assert.ok(!("OffscreenCanvas" in globalThis) && !("DOMParser" in globalThis) && !("createImageBitmap" in globalThis)),
};

const only = process.argv.slice(2);
assert.deepEqual(Object.keys(checks).sort(), listTools().map((t) => t.id).sort(), "every tool needs a check");
let failed = 0;
for (const [name, check] of [...Object.entries(checks), ...Object.entries(rules)]) {
  if (only.length && !only.includes(name)) continue;
  const start = performance.now();
  try {
    await check();
    console.log(`✓ ${name.padEnd(36)}${String(Math.round(performance.now() - start)).padStart(6)} ms`);
  } catch (e) {
    failed++;
    console.log(`✗ ${name}: ${e.message.slice(0, 400)}`);
  }
}
console.log(failed ? `\n${failed} failed` : "\nall passed");
process.exitCode = failed ? 1 : 0;
