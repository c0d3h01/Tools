/*
 * The package in a web page of someone else's: a small app is built with
 * Vite, served under a strict security policy, and every tool runs in it.
 * Any request to another address fails the test.
 * Usage: node browser.mjs <folder the package is installed in>
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { dirname, extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { build } from "vite";

const installed = process.argv[2];
const app = join(installed, "app");
const data = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "testdata");
await mkdir(join(app, "public"), { recursive: true });
execFileSync(join(installed, "node_modules", ".bin", "tools"), ["assets", join(app, "public", "engine")]);
await writeFile(join(app, "index.html"), '<!doctype html><title>Their app</title><script type="module" src="/main.js"></script>');
await writeFile(join(app, "main.js"), 'import * as tools from "@c0d3h01/tools";\ntools.configure({ engine: "/engine/" });\nwindow.tools = tools;\n');
await build({ root: app, logLevel: "error", configFile: false });

const MIME = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm" };
const server = createServer(async (req, res) => {
  const path = normalize(new URL(req.url, "http://x").pathname);
  const file = path.startsWith("/testdata/") ? join(data, path.slice(10)) : join(app, "dist", path === "/" ? "index.html" : path);
  try {
    const body = await readFile(file);
    res.setHeader("Content-Type", MIME[extname(file)] ?? "application/octet-stream");
    res.setHeader("Content-Security-Policy", "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; img-src 'self' blob: data:; font-src 'self' data:; style-src 'self' 'unsafe-inline'");
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch();
const page = await browser.newPage();
const elsewhere = [];
const problems = [];
page.on("request", (r) => !r.url().startsWith(origin) && !/^(data|blob):/.test(r.url()) && elsewhere.push(r.url()));
page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
page.on("pageerror", (e) => problems.push(e.message));
await page.goto(origin);

const results = await page.evaluate(async () => {
  const { listTools, runTool } = window.tools;
  const get = async (name) => new File([await (await fetch(`/testdata/${name}`)).blob()], name);
  const text = (name, content) => new File([content], name);
  const pdf = await get("sample.pdf");
  const form = await get("form.pdf");
  const png = await get("sample-image.png");
  const locked = (await runTool("protect", pdf, { userPassword: "s3cret" })).files[0];
  const c = new OffscreenCanvas(1600, 400);
  const g = c.getContext("2d");
  g.fillStyle = "#fff";
  g.fillRect(0, 0, 1600, 400);
  g.fillStyle = "#111";
  g.font = "bold 72px sans-serif";
  g.fillText("Invoice number 48213", 100, 200);
  const scan = (await runTool("jpg-to-pdf", new File([await c.convertToBlob()], "scan.png"), { dpi: 200 })).files[0];
  const zip = (await runTool("zip-files", [text("a.txt", "hello")])).files[0];
  const cases = {
    merge: [[pdf, form]], split: [pdf, { mode: "each" }], "remove-pages": [pdf, { pages: "2" }], "extract-pages": [pdf, { pages: "1" }], ocr: [scan, { alsoText: true }],
    "fill-form": [form, { values: { [JSON.parse(await new Blob([(await runTool("export-form", form)).files[0].bytes]).text()).fields.find((f) => f.type === "text").name]: "Ada" } }], "export-form": [form], "extract-images": [scan], unlock: [locked, { password: "s3cret" }], redact: [pdf, { terms: "Quarterly" }], compare: [[pdf, form]], protect: [pdf, { userPassword: "s3cret" }],
    "word-to-pdf": [await get("sample.docx")], "powerpoint-to-pdf": [await get("sample.pptx")], "excel-to-pdf": [text("a.csv", "a,b\n1,2")], "html-to-pdf": [text("a.html", "<h1>Hello</h1><p>There")], watermark: [pdf, { text: "नमस्ते" }],
    "crop-image": [png, { mode: "ratio" }], "hash-file": [pdf], "zip-files": [[pdf]], unzip: [zip], base64: [pdf], "format-json": [[], { text: "[1]" }], "csv-to-json": [[], { text: "a,b\n1,2" }], "json-to-csv": [[], { text: '[{"a":1}]' }], "qr-code": [[], { text: "hello" }], "jpg-to-pdf": [[png, await get("sample-jpeg.tif")]],
  };
  const out = {};
  for (const t of listTools()) {
    const input = cases[t.id] ?? [t.accept.startsWith(".pdf") ? pdf : png];
    try {
      const r = await runTool(t.id, ...input);
      if (!r.files.length || r.files.some((f) => !f.bytes.length)) throw new Error("no output");
      out[t.id] = t.id === "ocr" ? new TextDecoder().decode(r.files[1].bytes) : "ok";
    } catch (e) {
      out[t.id] = `failed: ${e.message}`;
    }
  }
  const path = await runTool("rotate", "in.pdf").catch((e) => e.message);
  return { out, path, isToolError: await runTool("pdf-to-text", locked).catch((e) => e instanceof window.tools.ToolError && e.code) };
});
await browser.close();
server.close();

const failed = Object.entries(results.out).filter(([, r]) => r.startsWith("failed"));
for (const [id, r] of failed) console.log(`✗ ${id}: ${r}`);
console.log(`${50 - failed.length}/50 tools ran in the browser`);
assert.equal(failed.length, 0);
assert.match(results.out.ocr, /Invoice number 48213/);
assert.match(results.path, /not a path/);
assert.equal(results.isToolError, "password_required");
assert.deepEqual(elsewhere, [], "requests to other addresses");
assert.deepEqual(problems, [], "console errors");
console.log("no request left the app's own address");
