import { describe, expect, it } from "vitest";
import { digestHex, parseExpected } from "~/engine/util/hash";
import { buildIco, contrastRatio, fromBase64, sniffFile, toBase64 } from "~/engine/util/data";
import { csvCell } from "~/engine/util/files";
import { CoreError } from "~/engine/core";
import { base64, csvToJson, formatJson, hashFile, jsonToCsv, qrModules, qrSvg, unzipFile, zipFiles } from "~/engine/tools/data";
import type { InputFile, ToolContext } from "~/engine/types";
import { zipOf } from "./helpers";

const ctx: ToolContext = { progress: () => {}, signal: new AbortController().signal, assets: {} };
const enc = (s: string) => new TextEncoder().encode(s);
const dec = (b: Uint8Array) => new TextDecoder().decode(b);
const f = (name: string, text: string | Uint8Array, type = "text/plain"): InputFile => ({ name, type, bytes: typeof text === "string" ? enc(text) : text });

describe("checksums", () => {
  it("matches published test vectors", async () => {
    expect(await digestHex("md5", enc(""))).toBe("d41d8cd98f00b204e9800998ecf8427e");
    expect(await digestHex("md5", enc("The quick brown fox jumps over the lazy dog"))).toBe("9e107d9d372bb6826bd81d3542a419d6");
    expect(await digestHex("md5", enc("a".repeat(1000)))).toBe("cabe45dcc9ae5b66ba86600cca6b8ba8");
    expect(await digestHex("crc32", enc("123456789"))).toBe("cbf43926");
    expect(await digestHex("sha256", enc("abc"))).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    expect(await digestHex("sha1", enc("abc"))).toBe("a9993e364706816aba3e25717850c26c9cd0d89d");
    expect(await digestHex("crc32", enc(""))).toBe("00000000");
  });

  it("reads a pasted checksum in common formats", () => {
    const h = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    expect(parseExpected(`${h.toUpperCase()}  ubuntu.iso`)).toBe(h);
    expect(parseExpected(`SHA256 (deadbeef.iso) = ${h}`)).toBe(h);
    expect(parseExpected("not a hash")).toBeNull();
  });

  it("verifies against an expected value and spots identical files", async () => {
    const sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const ok = await hashFile([f("a.txt", "abc")], { algorithms: ["md5"], expected: sha }, ctx);
    expect(ok.report?.[0]).toMatchObject({ label: "Checksum", tone: "good" });
    expect(dec(ok.files[0]!.bytes)).toContain(`SHA256 (a.txt) = ${sha}`);
    const bad = await hashFile([f("a.txt", "abd")], { algorithms: ["sha256"], expected: sha }, ctx);
    expect(bad.report?.[0]?.tone).toBe("bad");
    const two = await hashFile([f("a.txt", "abc"), f("b.txt", "abc")], { algorithms: ["sha256"] }, ctx);
    expect(two.report?.find((r) => r.label === "Files")?.tone).toBe("good");
    expect(dec(two.files[0]!.bytes)).toBe(`${sha}  a.txt\n${sha}  b.txt\n`);
  });

  it("hashes pasted text and rejects a garbled expected value", async () => {
    const r = await hashFile([], { text: "abc", algorithms: ["sha1"] }, ctx);
    expect(r.report?.[0]?.value).toBe("a9993e364706816aba3e25717850c26c9cd0d89d");
    await expect(hashFile([f("a", "x")], { expected: "12345" }, ctx)).rejects.toThrow(/known length/);
  });
});

describe("base64", () => {
  it("round-trips every length and decodes url-safe, unpadded and data URIs", () => {
    for (let n = 0; n < 10; n++) {
      const b = Uint8Array.from({ length: n }, (_, i) => (i * 97 + 13) & 255);
      expect(toBase64(b)).toBe(Buffer.from(b).toString("base64"));
      if (n) expect(Array.from(fromBase64(toBase64(b)).bytes)).toEqual(Array.from(b));
    }
    expect(dec(fromBase64("aGk_").bytes)).toBe(dec(fromBase64("aGk/").bytes));
    expect(dec(fromBase64("aGVsbG8").bytes)).toBe("hello");
    const uri = fromBase64("data:image/png;base64,iVBORw0KGgo=");
    expect(uri.mime).toBe("image/png");
    expect(uri.bytes[1]).toBe(0x50);
    expect(() => fromBase64("abc$")).toThrow(CoreError);
  });

  it("wraps at 76 characters", () => {
    const text = toBase64(new Uint8Array(200), 76);
    expect(text.split("\n").every((l) => l.length <= 76)).toBe(true);
    expect(text.replace(/\n/g, "")).toBe(Buffer.from(new Uint8Array(200)).toString("base64"));
  });

  it("encodes to a data URI and decodes back to a typed file", async () => {
    const png = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    const e = await base64([f("dot.png", png, "image/png")], { mode: "encode", dataUri: true }, ctx);
    const text = dec(e.files[0]!.bytes);
    expect(text).toBe("data:image/png;base64,iVBORw0KGgo=");
    const d = await base64([f("dot-base64.txt", text)], { mode: "decode" }, ctx);
    expect(d.files[0]).toMatchObject({ name: "dot.png", type: "image/png" });
    await expect(base64([], { mode: "decode", text: "%%%" }, ctx)).rejects.toThrow(/isn't Base64/);
    await expect(base64([], { mode: "decode", text: "abc$" }, ctx)).rejects.toThrow(/character 4 is not allowed/);
  });

  it("sniffs common file types", () => {
    expect(sniffFile(enc("%PDF-1.7")).ext).toBe("pdf");
    expect(sniffFile(enc('{"a":1}')).ext).toBe("json");
    expect(sniffFile(enc("<svg xmlns='x'/>")).ext).toBe("svg");
    expect(sniffFile(Uint8Array.from([0, 1, 2, 3, 0xff])).ext).toBe("bin");
  });
});

describe("JSON", () => {
  it("points at the line and column of a mistake", async () => {
    const text = '{\n  "a": 1,\n  "b": 2,\n}';
    const err = await formatJson([], { text }, ctx).then(
      () => null,
      (e: Error) => e,
    );
    expect(String(err?.message)).toMatch(/line 4, column \d+/);
    expect(String(err?.message)).not.toMatch(/position/);
  });

  it("formats, minifies and sorts", async () => {
    const pretty = await formatJson([], { text: '{"b":1,"a":[1,2]}', sortKeys: true, indent: "2" }, ctx);
    expect(dec(pretty.files[0]!.bytes)).toBe('{\n  "a": [\n    1,\n    2\n  ],\n  "b": 1\n}\n');
    const min = await formatJson([f("x.json", '{ "a" : 1 }')], { mode: "minify" }, ctx);
    expect(min.files[0]!.name).toBe("x-min.json");
    expect(dec(min.files[0]!.bytes)).toBe('{"a":1}');
    await expect(formatJson([f("bad.json", '{"a":}')], {}, ctx)).rejects.toThrow(/line 1, column/);
    const sorted = await formatJson([], { text: JSON.stringify({ b: { d: 1, c: 2 }, a: 0 }), sortKeys: true, mode: "minify" }, ctx);
    expect(dec(sorted.files[0]!.bytes)).toBe('{"a":0,"b":{"c":2,"d":1}}');
  });

  it("rejects an empty file", async () => {
    await expect(formatJson([f("empty.json", "  \n")], {}, ctx)).rejects.toThrow(/empty/);
  });
});

describe("CSV", () => {
  const rows = async (text: string, delimiter: string) => JSON.parse(dec((await csvToJson([], { text, delimiter, header: false, types: false }, ctx)).files[0]!.bytes));
  const separator = async (text: string) => (await csvToJson([], { text }, ctx)).report?.find((r) => r.label === "Separator")?.value;

  it("parses quotes, doubled quotes, line breaks and CRLF", async () => {
    expect(await rows('a,b\r\n"x, y","say ""hi"""\n"two\nlines",3\n', ",")).toEqual([
      ["a", "b"],
      ["x, y", 'say "hi"'],
      ["two\nlines", "3"],
    ]);
    expect(await rows("\ufeffa;b", ";")).toEqual([["a", "b"]]);
  });

  it("detects the separator and types values", async () => {
    expect(await separator("a;b;c\n1;2;3")).toBe("Semicolon");
    expect(await separator("a\tb\n1\t2")).toBe("Tab");
    expect(await separator('name,note\n"Ada","a; b"')).toBe("Comma");
    const typed = await csvToJson([], { text: "42,-1.5,007,true,", delimiter: ",", header: false }, ctx);
    expect(JSON.parse(dec(typed.files[0]!.bytes))).toEqual([[42, -1.5, "007", true, null]]);
    const head = await csvToJson([], { text: "id,,id\n1,2,3" }, ctx);
    expect(Object.keys(JSON.parse(dec(head.files[0]!.bytes))[0])).toEqual(["id", "column_2", "id_2"]);
  });

  it("converts CSV to JSON records", async () => {
    const r = await csvToJson([f("people.csv", "name;age;zip\nAda;36;01234\n")], {}, ctx);
    expect(JSON.parse(dec(r.files[0]!.bytes))).toEqual([{ name: "Ada", age: 36, zip: "01234" }]);
    expect(r.files[0]!.name).toBe("people.json");
  });

  it("converts JSON to CSV with nested columns and safe cells", async () => {
    const json = JSON.stringify({ data: [{ name: "Ada", address: { city: "London" }, tags: ["a", "b"] }, { name: "=cmd()", extra: 1 }] });
    const r = await jsonToCsv([f("api.json", json)], { bom: false }, ctx);
    expect(dec(r.files[0]!.bytes)).toBe("name,address.city,tags,extra\r\nAda,London,a; b,\r\n'=cmd(),,,1\r\n");
    const semi = await jsonToCsv([], { text: '[["a;b", 1]]', delimiter: ";" }, ctx);
    expect(dec(semi.files[0]!.bytes)).toContain('"a;b";1');
    await expect(jsonToCsv([], { text: "5" }, ctx)).rejects.toThrow(/no list of records/);
    const nested = await jsonToCsv([], { text: JSON.stringify([{ a: { b: { c: 1 } }, d: [{ x: 1 }] }]), bom: false }, ctx);
    expect(dec(nested.files[0]!.bytes)).toBe('a.b.c,d\r\n1,"[{""x"":1}]"\r\n');
  });

  it("keeps csvCell safe when passed straight to Array.map", () => {
    expect(["0", "a0"].map(csvCell)).toEqual(["0", "a0"]);
    expect(csvCell("a;b", ";")).toBe('"a;b"');
  });
});

describe("ZIP", () => {
  it("zips and unzips, flattening folders and keeping names unique", async () => {
    const z = await zipFiles([f("a.txt", "hello hello hello"), f("a.txt", "second"), f("photo.jpg", new Uint8Array(50))], { name: "bundle" }, ctx);
    expect(z.files[0]!.name).toBe("bundle.zip");
    const u = await unzipFile([f("bundle.zip", z.files[0]!.bytes, "application/zip")], {}, ctx);
    expect(u.files.map((x) => x.name).sort()).toEqual(["a-2.txt", "a.txt", "photo.jpg"]);
    const nested = zipOf({ "docs/readme.md": "# Hi", "__MACOSX/._readme.md": "x", "docs/.DS_Store": "x" });
    const n = await unzipFile([f("n.zip", nested)], {}, ctx);
    expect(n.files.map((x) => x.name)).toEqual(["readme.md"]);
    await expect(unzipFile([f("x.zip", enc("not a zip"))], {}, ctx)).rejects.toThrow(/not a ZIP/);
    await expect(unzipFile([f("x.zip", Uint8Array.from([0x50, 0x4b, 3, 4, 9, 9, 9]))], {}, ctx)).rejects.toThrow(/damaged/);
  });
});

describe("QR and icons", () => {
  it("draws a QR code as one SVG path", () => {
    const qr = qrModules("https://example.com", "M", 4);
    const n = qr.modules.length;
    expect(n).toBe(17 + 4 * qr.version + 8);
    expect(qr.modules[0]?.[0]).toBe(false);
    expect(qr.modules[4]?.[4]).toBe(true);
    const svg = qrSvg(qr.modules, "#000000", "#ffffff");
    expect(svg).toContain(`viewBox="0 0 ${n} ${n}"`);
    expect(svg.match(/<path/g)).toHaveLength(1);
    expect(contrastRatio("#000000", "#ffffff")).toBeCloseTo(21, 0);
  });

  it("says when text is too long for one QR code", () => {
    expect(() => qrModules("a".repeat(3000), "H", 4)).toThrow(/too long for one QR code/);
  });

  it("packs PNGs into a valid ICO directory", () => {
    const ico = buildIco([
      { size: 16, png: new Uint8Array(10) },
      { size: 256, png: new Uint8Array(20) },
    ]);
    const v = new DataView(ico.buffer);
    expect([v.getUint16(0, true), v.getUint16(2, true), v.getUint16(4, true)]).toEqual([0, 1, 2]);
    expect(ico[6]).toBe(16);
    expect(ico[22]).toBe(0); // 256 is stored as 0
    expect(v.getUint32(6 + 12, true)).toBe(38);
    expect(v.getUint32(22 + 12, true)).toBe(48);
    expect(ico.length).toBe(68);
  });
});
