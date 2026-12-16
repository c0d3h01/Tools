// Loads the built module and calls through it, as the site does.
// Build it first: cargo build --release --target wasm32-unknown-unknown -p tools-wasm
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { CoreError, call, init } from "../js/tools-core.js";

const wasm = new URL("../target/wasm32-unknown-unknown/release/tools_wasm.wasm", import.meta.url);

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
