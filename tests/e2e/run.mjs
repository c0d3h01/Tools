// End-to-end check: runs every tool in Chromium against the built site.
//
//   npm run build && npm run test:e2e
//   BASE_URL=https://staging.example npm run test:e2e   (skip the local server)
//
// The local server is `astro preview` (static files only, no /api), so AI
// features exercise their on-device fallbacks; tools that need the API are
// expected to report it as unavailable. Screenshots land in test-results/e2e.
import { spawn } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { call as core, init as initCore } from "../../vendor/tools-core/tools-core.js";
import { createCanvas } from "@napi-rs/canvas";
import { PDFDocument } from "@cantoo/pdf-lib";
import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";

const root = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const out = join(root, "test-results", "e2e");
const data = (f) => join(root, "testdata", f);
const only = process.argv.slice(2);

/* ------------------------------------------------------------- fixtures */

/** Builds a ZIP with Tools' own Rust core, deflating every entry. */
function zipText(files) {
  const entries = Object.entries(files).map(([name, text]) => ({ name, bytes: new TextEncoder().encode(text), level: 6 }));
  return core("zip.build", { entries });
}

async function fixtures() {
  await mkdir(out, { recursive: true });
  await initCore(await readFile(join(root, "vendor", "tools-core", "tools-core.wasm")));
  const csv = join(out, "sample.csv");
  await writeFile(csv, "Item,Qty,Price\nPaper,10,4.50\nInk,2,19.99\nStaples,100,0.02\n");
  const html = join(out, "sample.html");
  await writeFile(html, "<!doctype html><title>Sample</title><h1>Quarterly note</h1><p>Tools renders <strong>HTML</strong> on the device.</p><ul><li>One</li><li>Two</li></ul><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>");
  const xlsx = join(out, "sample.xlsx");
  const sheet = `<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Sales</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>1200.5</v></c></row></sheetData></worksheet>`;
  await writeFile(
    xlsx,
    zipText({
      "[Content_Types].xml": `<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>`,
      "_rels/.rels": `<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
      "xl/workbook.xml": `<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sales" sheetId="1" r:id="rId1"/></sheets></workbook>`,
      "xl/_rels/workbook.xml.rels": `<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>`,
      "xl/worksheets/sheet1.xml": sheet,
    }),
  );
  // An image-only page, like a scan, so OCR has something to recognise.
  const scan = join(out, "scan.pdf");
  const canvas = createCanvas(1700, 2200);
  const g = canvas.getContext("2d");
  g.fillStyle = "#fff";
  g.fillRect(0, 0, 1700, 2200);
  g.fillStyle = "#111";
  g.font = "bold 72px sans-serif";
  g.fillText("Invoice number 48213", 160, 300);
  g.font = "56px sans-serif";
  g.fillText("Delivered to the north warehouse", 160, 420);
  const scanDoc = await PDFDocument.create();
  const img = await scanDoc.embedPng(await canvas.encode("png"));
  scanDoc.addPage([612, 792]).drawImage(img, { x: 0, y: 0, width: 612, height: 792 });
  await writeFile(scan, await scanDoc.save());

  // A large photo drawn small, so Compress has real work: about 2.9 MB of
  // pixels placed in a 2-inch box.
  const photo = join(out, "photo.pdf");
  const big = createCanvas(1800, 1800);
  const pg = big.getContext("2d");
  for (let y = 0; y < 1800; y += 6) for (let x = 0; x < 1800; x += 6) {
    pg.fillStyle = `rgb(${(x * 7 + y) % 256},${(y * 3) % 256},${(x ^ y) % 256})`;
    pg.fillRect(x, y, 6, 6);
  }
  const photoDoc = await PDFDocument.create();
  const photoImg = await photoDoc.embedPng(await big.encode("png"));
  photoDoc.addPage([612, 792]).drawImage(photoImg, { x: 72, y: 500, width: 144, height: 144 });
  await writeFile(photo, await photoDoc.save());
  // A detailed camera-style JPEG at high quality, for the image tools.
  const jpg = join(out, "camera.jpg");
  const cam = createCanvas(1600, 1200);
  const cg = cam.getContext("2d");
  const grad = cg.createLinearGradient(0, 0, 1600, 1200);
  grad.addColorStop(0, "#2a6f97");
  grad.addColorStop(1, "#f4a261");
  cg.fillStyle = grad;
  cg.fillRect(0, 0, 1600, 1200);
  for (let k = 0; k < 400; k++) {
    cg.fillStyle = `hsl(${(k * 37) % 360} 60% ${30 + (k % 40)}%)`;
    cg.beginPath();
    cg.arc((k * 97) % 1600, (k * 53) % 1200, 6 + (k % 30), 0, Math.PI * 2);
    cg.fill();
  }
  await writeFile(jpg, await cam.encode("jpeg", 97));
  const json = join(out, "records.json");
  await writeFile(json, JSON.stringify([{ name: "Ada", address: { city: "London" } }, { name: "Grace", address: { city: "New York" } }]));
  const zip = join(out, "bundle.zip");
  await writeFile(zip, zipText({ "notes/readme.txt": "Hello from a ZIP", "data.json": '{"ok":true}' }));
  const b64 = join(out, "hello-base64.txt");
  await writeFile(b64, Buffer.from("%PDF-1.4 not really a pdf").toString("base64"));
  return { scan, photo, csv, html, xlsx, jpg, json, zip, b64 };
}

/* ---------------------------------------------------------------- cases */

const pdf = data("sample.pdf");
const form = data("form.pdf");

/** files: inputs; fill: field id suffix → value; expect: "ok" | "unavailable" */
function cases(fx) {
  return {
    merge: { files: [pdf, form] },
    split: {},
    "remove-pages": { fill: { pages: "2" } },
    "extract-pages": { fill: { pages: "1, 3" } },
    rotate: {},
    "n-up": {},
    booklet: {},
    // 144 pt drawn at 150 dpi needs 300 px, not 1800: the image should shrink to well under a third.
    compress: { files: [fx.photo], keep: "compressed", maxRatio: 0.3 },
    repair: {},
    ocr: { files: [fx.scan], timeout: 240_000, keep: "ocr", expectText: /invoice\s+number\s+48213/i },
    pdfa: {},
    flatten: { files: [form] },
    "jpg-to-pdf": { files: [data("sample-image.png")] },
    "scan-to-pdf": { files: [data("sample-image.png")] },
    "word-to-pdf": { files: [data("sample.docx")] },
    "powerpoint-to-pdf": { files: [data("sample.pptx")] },
    "excel-to-pdf": { files: [fx.xlsx] },
    "html-to-pdf": { files: [fx.html] },
    "pdf-to-jpg": {},
    "pdf-to-word": {},
    "pdf-to-powerpoint": {},
    "pdf-to-excel": {},
    "pdf-to-text": {},
    "pdf-to-markdown": {},
    "extract-images": { allowEmpty: true },
    "page-numbers": {},
    watermark: {},
    metadata: { fill: { title: "Tools e2e" }, waitFor: "#metadata-title" },
    protect: { fill: { userPassword: "s3cret" }, keep: "protected" },
    unlock: { from: "protected", password: "s3cret" },
    compare: { files: [pdf, form] },
    "fill-form": { files: [form], fillForm: true },
    "export-form": { files: [form] },
    "compress-image": { files: [fx.jpg], keep: "image-compressed", maxRatio: 0.8 },
    "resize-image": { files: [fx.jpg] },
    "convert-image": { files: [fx.jpg, data("sample-image.png")] },
    "crop-image": { files: [fx.jpg] },
    "rotate-image": { files: [fx.jpg] },
    "clean-image": { files: [fx.jpg] },
    "make-favicon": { files: [fx.jpg] },
    "hash-file": { files: [pdf, form] },
    "zip-files": { files: [pdf, fx.csv, fx.jpg] },
    unzip: { files: [fx.zip] },
    base64: { files: [fx.b64], click: "Decode" },
    "format-json": { files: [fx.json] },
    "csv-to-json": { files: [fx.csv] },
    "json-to-csv": { files: [fx.json] },
    "qr-code": { files: null, fill: { text: "https://example.com" } },
    summarize: {},
    translate: { expect: "unavailable" },
    crop: {},
    redact: { fill: { terms: "Quarterly" } },
    "ask-pdf": { chat: true },
  };
}

/* ---------------------------------------------------------------- runner */

async function serve() {
  if (process.env.BASE_URL) return { base: process.env.BASE_URL.replace(/\/$/, ""), stop: () => {} };
  // `astro preview` detaches and keeps one server per project; stop it afterwards.
  const port = 4329;
  const base = `http://localhost:${port}`;
  const stop = () => spawn("npx", ["astro", "preview", "stop"], { cwd: root, stdio: "ignore" });
  spawn("npx", ["astro", "preview", "--port", String(port)], { cwd: root, stdio: "ignore" });
  for (let i = 0; i < 60; i++) {
    try {
      if ((await fetch(base)).ok) return { base, stop };
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
  }
  stop();
  throw new Error("astro preview did not start");
}

async function runForm(page, id, c, kept) {
  const input = page.locator(".dropzone input[type=file]").first();
  const files = c.from ? [kept[c.from]] : c.files === undefined ? [pdf] : c.files;
  if (files) await input.setInputFiles(files);
  if (c.click) await page.locator(".runner > form").getByText(c.click, { exact: true }).click();
  if (c.waitFor) await page.waitForFunction((sel) => document.querySelector(sel)?.value, c.waitFor, { timeout: 15_000 }).catch(() => {});
  if (c.fillForm) {
    await page.locator(".form-filler input.input").first().fill("Ada Lovelace", { timeout: 15_000 });
  }
  for (const [key, value] of Object.entries(c.fill ?? {})) await page.locator(`#${id}-${key}`).fill(value);
  await page.locator(".runner > form button[type=submit]").click();
  if (c.password) {
    await page.locator("#pdf-password").fill(c.password, { timeout: 20_000 });
    await page.locator("dialog button[type=submit]").click();
  }
  await page.waitForSelector("#results-title, .notice--danger", { timeout: c.timeout ?? 90_000 });
}

async function runChat(page) {
  await page.locator(".dropzone input[type=file]").first().setInputFiles(pdf);
  const q = page.locator("#chat-q");
  await q.fill("What is this document about?", { timeout: 30_000 });
  await q.press("Enter");
  await page.waitForFunction(() => {
    const m = [...document.querySelectorAll(".msg--assistant")].at(-1);
    return m && !m.querySelector(".typing") && m.textContent.trim().length > 20;
  }, null, { timeout: 60_000 });
  return page.locator(".msg--assistant").last().innerText();
}

async function main() {
  const fx = await fixtures();
  const all = cases(fx);
  const ids = only.length ? only : Object.keys(all);
  const { base, stop } = await serve();
  const browser = await chromium.launch();
  const results = [];
  const kept = {};
  try {
    for (const id of ids) {
      const c = all[id];
      const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1360, height: 900 } });
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));
      page.on("console", (m) => m.type() === "error" && !/favicon|api\/health|404/.test(m.text()) && errors.push(m.text()));
      const started = Date.now();
      let status = "fail";
      let detail = "";
      try {
        await page.goto(`${base}/tools/${id}/`, { waitUntil: "networkidle" });
        if (c.chat) detail = (await runChat(page)).replace(/\s+/g, " ").slice(0, 80);
        else await runForm(page, id, c, kept);
        if (!c.chat) {
          const failed = (await page.locator(".notice--danger").count()) ? await page.locator(".notice--danger").first().textContent() : null;
          if (failed && !(await page.locator("#results-title").count())) {
            detail = failed.trim();
            status = c.expect === "unavailable" && /not available|reach|service/i.test(detail) ? "expected" : c.allowEmpty && /no images|empty|found/i.test(detail) ? "expected" : "fail";
          } else {
            const rows = await page.locator(".download").count();
            const sizes = await page.locator(".download__size").allTextContents();
            detail = `${rows} file(s): ${sizes.join(", ")}`;
            status = rows > 0 && !sizes.some((s) => /^0 B$/.test(s.trim())) ? "ok" : "fail";
            if (c.keep && rows) {
              const [download] = await Promise.all([page.waitForEvent("download"), page.locator(".download .btn--primary").first().click()]);
              kept[c.keep] = join(out, `${c.keep}.pdf`);
              await download.saveAs(kept[c.keep]);
              if (c.maxRatio) {
                const ratio = (await readFile(kept[c.keep])).length / (await readFile(c.files[0])).length;
                detail += ` — ${(ratio * 100).toFixed(1)}% of input`;
                if (ratio > c.maxRatio) status = "fail";
              }
              if (c.expectText) {
                status = "fail"; // until the text is found
                const task = pdfjs.getDocument({ data: new Uint8Array(await readFile(kept[c.keep])), verbosity: 0 });
                const doc = await task.promise;
                let text = "";
                for (let n = 1; n <= doc.numPages; n++) text += (await (await doc.getPage(n)).getTextContent()).items.map((it) => it.str).join(" ") + " ";
                await task.destroy();
                if (!c.expectText.test(text)) {
                  detail += ` — text not found: ${text.replace(/\s+/g, " ").trim().slice(0, 80) || "(none)"}`;
                } else {
                  status = "ok";
                  detail += " — text verified";
                }
              }
            }
          }
        } else status = detail ? "ok" : "fail";
      } catch (e) {
        detail = String(e.message ?? e).split("\n")[0];
      }
      await page.screenshot({ path: join(out, `${id}.png`), fullPage: false }).catch(() => {});
      if (errors.length && status === "ok") detail += ` [console: ${errors[0].slice(0, 120)}]`;
      results.push({ id, status, ms: Date.now() - started, detail });
      console.log(`${status === "ok" ? "✓" : status === "expected" ? "○" : "✗"} ${id.padEnd(18)} ${String(Date.now() - started).padStart(6)} ms  ${detail}`);
      await context.close();
    }
  } finally {
    await browser.close();
    stop();
  }
  await writeFile(join(out, "report.json"), JSON.stringify(results, null, 2));
  const failed = results.filter((r) => r.status === "fail");
  console.log(`\n${results.length - failed.length}/${results.length} passed${failed.length ? `; failed: ${failed.map((r) => r.id).join(", ")}` : ""}`);
  process.exit(failed.length ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
