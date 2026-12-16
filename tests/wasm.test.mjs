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
