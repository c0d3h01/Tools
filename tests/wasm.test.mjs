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
