/*
 * Runs the code samples in docs/integrating.md exactly as they are printed:
 * node guide.mjs <folder the package is installed in>
 */
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { copyFile, readFile, readdir, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { dirname, extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const here = dirname(fileURLToPath(import.meta.url));
const data = join(here, "..", "..", "..", "testdata");
const app = process.argv[2];
const guide = await readFile(join(here, "..", "docs", "integrating.md"), "utf8");
const samples = [...guide.matchAll(/^```(\w+)\n([\s\S]*?)^```$/gm)].map(([, language, code]) => ({ language, code }));
const sample = (language, text) => {
  const found = samples.filter((s) => s.language === language && s.code.includes(text));
  assert.equal(found.length, 1, `one ${language} sample with ${text}`);
  return found[0].code;
};
const node = (file) => execFileSync(process.execPath, [file], { cwd: app, encoding: "utf8" });

for (const f of ["report.pdf", "cover.pdf"]) await copyFile(join(data, "sample.pdf"), join(app, f));

/* Commands */
const commands = samples.filter((s) => s.language === "sh").flatMap((s) => s.code.split("\n")).filter((line) => line.startsWith("npx @c0d3h01/tools "));
assert.ok(commands.length >= 4);
for (const line of commands) execFileSync("sh", ["-c", line], { cwd: app, stdio: ["ignore", "pipe", "pipe"] });
console.log(`✓ ${commands.length} commands`);

/* Node, one after another tool, and as a server */
await writeFile(join(app, "script.mjs"), sample("js", "saveFiles"));
assert.match(node("script.mjs"), /out\//);
console.log("✓ Node script");

await writeFile(join(app, "server.mjs"), sample("js", "createServer"));
const child = spawn(process.execPath, ["server.mjs"], { cwd: app, stdio: "inherit" });
try {
  const send = (body) => fetch("http://127.0.0.1:3000", { method: "POST", body });
  const pdf = await readFile(join(app, "report.pdf"));
  let response;
  for (let i = 0; i < 50 && !response; i++) response = await send(pdf).catch(() => new Promise((r) => setTimeout(r, 100)));
  assert.match(await response.text(), /Quarterly Field Report/);
  const wrong = await send("not a pdf");
  assert.equal(wrong.status, 400);
  assert.equal((await wrong.json()).code, "not_pdf");
} finally {
  child.kill();
}
console.log("✓ Node server");

/* An agent's tools */
await writeFile(join(app, "agent.mjs"), sample("js", "definitions"));
await writeFile(
  join(app, "agent-run.mjs"),
  'import { answer, definitions } from "./agent.mjs";\nconst ok = await answer({ name: "pdf_to_markdown", input: {} }, "report.pdf");\nconst bad = await answer({ name: "compress", input: { size: 1 } }, "report.pdf");\nconsole.log(JSON.stringify([definitions.length, definitions[0].input_schema.type, ok.files.length, bad.error]));\n',
);
const [count, type, files, error] = JSON.parse(node("agent-run.mjs"));
assert.deepEqual([count, type, files], [3, "object", 1]);
assert.match(error, /no option `size`/);
console.log("✓ agent tools");

/* Python, where there is one */
await writeFile(join(app, "run.py"), sample("python", "subprocess"));
try {
  execFileSync("python3", ["--version"], { stdio: "ignore" });
  assert.match(execFileSync("python3", ["run.py"], { cwd: app, encoding: "utf8" }), /report.*\.txt/);
  console.log("✓ Python");
} catch (e) {
  if (e.code !== "ENOENT") throw e;
  console.log("○ Python isn't installed here");
}

/* The page without a build step. The commands above made its engine folder. */
await writeFile(join(app, "page.html"), `<!doctype html><title>Page</title>${sample("html", "tools-engine/tools.js")}`);
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm" };
const server = createServer(async (req, res) => {
  const path = normalize(new URL(req.url, "http://x").pathname);
  const body = await readFile(join(app, path)).catch(() => null);
  if (!body) return res.writeHead(404).end();
  res.setHeader("Content-Type", TYPES[extname(path)] ?? "application/octet-stream");
  res.end(body);
}).listen(0, "127.0.0.1");
await new Promise((r) => server.once("listening", r));
const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto(`http://127.0.0.1:${server.address().port}/page.html`);
await page.setInputFiles("#photo", join(data, "sample-image.png"));
await page.waitForSelector("#status a[download]", { timeout: 20_000 });
await browser.close();
server.close();
console.log("✓ plain HTML page");
assert.ok((await readdir(join(app, "tools-engine"))).includes("tools.js"));
console.log("all passed");
