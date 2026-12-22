// Checks the JavaScript codec without the WebAssembly module.
import assert from "node:assert/strict";
import { test } from "node:test";
import { decodeValue, encodeValue } from "../js/tools-core.js";

test("round-trips every kind of value", () => {
  const v = { n: null, t: true, f: false, x: -1.5, s: "héllo ✓", b: new Uint8Array([0, 255, 7]), l: [1, "", [2]], m: { a: { b: 1 } } };
  assert.deepEqual(decodeValue(encodeValue(v)), v);
});

test("drops undefined map entries", () => {
  assert.deepEqual(decodeValue(encodeValue({ a: undefined, b: 1 })), { b: 1 });
});

test("rejects trailing bytes", () => {
  const bytes = new Uint8Array([...encodeValue(1), 0]);
  assert.throws(() => decodeValue(bytes));
});
