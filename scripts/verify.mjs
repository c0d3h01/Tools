/*
 * Every check the project has, on this machine: `npm run verify`. GitHub
 * only lints, so run this before a pull request is merged or a release is
 * cut. The Rust core is included when it differs from master, or with --core.
 */
import { spawn, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { preview } from "astro";

const root = fileURLToPath(new URL("..", import.meta.url));
const logs = join(root, "test-results", "verify");
const modules = join(root, "core", "modules");
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
const failed = [];
await mkdir(logs, { recursive: true });

/** Runs one check, keeps its output in a log, and shows the end of it if the check fails. */
function run(name, command, env = {}) {
  const started = Date.now();
  return new Promise((done) => {
    let output = "";
    const child = spawn(command, { cwd: root, shell: true, stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, ...env } });
    for (const stream of [child.stdout, child.stderr]) stream.on("data", (d) => (output += d));
    child.on("close", async (code) => {
      const log = join(logs, `${name.replaceAll(" ", "-")}.log`);
      await writeFile(log, output);
      console.log(`${code === 0 ? "✓" : "✗"} ${name}  ${((Date.now() - started) / 1000).toFixed(0)} s`);
      if (code !== 0) {
        failed.push(name);
        console.log(`${output.trimEnd().split("\n").slice(-25).join("\n")}\n  Full output: ${log}`);
      }
      done(code === 0);
    });
  });
}
/** Stops here if anything failed: what comes next needs it. */
function stopIfFailed() {
  if (!failed.length) return;
  console.error(`\nFailed: ${failed.join(", ")}`);
  process.exit(1);
}
const fingerprint = async () => {
  const hash = createHash("sha256");
  for (const file of (await readdir(modules)).sort()) hash.update(file).update(await readFile(join(modules, file)));
  return hash.digest("hex");
};

let core = process.argv.includes("--core");
if (!core) {
  try {
    core = git("diff", "--name-only", git("merge-base", "origin/master", "HEAD"), "--", "core") !== "" || git("status", "--porcelain", "--", "core") !== "";
  } catch {
    core = true; // no origin/master to compare with
  }
}

await run("engine assets", "npm run vendor");
stopIfFailed();
if (core) {
  // First, because everything else uses the modules. The build is reproducible, so a fresh one must match.
  const before = await fingerprint();
  if ((await run("core build", "npm run core:build")) && (await fingerprint()) !== before) {
    failed.push("core/modules didn't match core/. It's rebuilt now: commit it");
  }
  stopIfFailed();
}

await Promise.all([
  run("lint", "npm run check"),
  run("unit tests", "npm test"),
  run("site build", "npx astro build"),
  ...(core ? [run("core lint", "npm run core:lint")] : []),
]);
stopIfFailed();

/** The core's own tests, one after another because they share a build folder. */
async function testCore() {
  const vendor = join(root, "public", "vendor");
  const TOOLS_OCR_TESSDATA = join(vendor, (await readdir(vendor)).find((name) => name.startsWith("ocr.")));
  await run("core tests", "npm run core:test", { TOOLS_OCR_TESSDATA });
  await run("core OCR with real language files", "cd core && cargo test -p tools-ocr --release --test real_model -- --ignored --nocapture", { TOOLS_OCR_TESSDATA });
  await run("core sizes", "cd core && node scripts/size-check.mjs modules/*.wasm");
}

const server = await preview({ root, server: { port: 4390 }, logLevel: "error" });
const BASE_URL = `http://localhost:${server.port}`;
await Promise.all([
  run("every tool in Chromium", "node tests/e2e/run.mjs", { BASE_URL }),
  run("interface", "node tests/e2e/ui.mjs", { BASE_URL }),
  run("npm package", "npm run sdk:test"),
  ...(core ? [testCore()] : []),
]);
await server.stop();

stopIfFailed();
console.log(`\nEverything passed${core ? "" : ". The Rust core is the same as on master, so it was left out: add -- --core to include it"}.`);
process.exit(0);
