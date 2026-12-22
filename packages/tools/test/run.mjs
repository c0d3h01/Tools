/*
 * Packs the package, installs it in an empty folder as anyone would, and runs
 * every check against that copy: `npm run sdk:test`.
 */
import { execFile, execFileSync } from "node:child_process";
import { mkdtemp, writeFile, copyFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..", "..");
const folder = await mkdtemp(join(tmpdir(), "tools-installed-"));
execFileSync("npm", ["pack", "--silent", "--pack-destination", folder], { cwd: join(here, ".."), stdio: ["ignore", "pipe", "inherit"] });
const { version } = JSON.parse(execFileSync("npm", ["pkg", "get", "version", "name", "--json"], { cwd: join(here, "..") }));
await writeFile(join(folder, "package.json"), '{ "private": true, "type": "module" }');
execFileSync("npm", ["install", "--no-audit", "--no-fund", "--silent", `./c0d3h01-tools-${version}.tgz`], { cwd: folder, stdio: "inherit" });
await copyFile(join(here, "types.ts"), join(folder, "types.ts"));

const run = (name, args, env = {}) =>
  new Promise((done) => {
    execFile(process.execPath, args, { env: { ...process.env, ...env }, maxBuffer: 1 << 26 }, (error, stdout, stderr) => {
      console.log(`\n== ${name}${error ? " FAILED" : ""}\n${stdout}${stderr}`.trimEnd());
      done(!error);
    });
  });
const passed = await Promise.all([
  run("every tool in Node", [join(here, "tools.mjs")], { TOOLS_PACKAGE: join(folder, "node_modules/@c0d3h01/tools/dist/node.js") }),
  run("command line and MCP", [join(here, "command-line.mjs"), folder]),
  run("every tool in a browser app", [join(here, "browser.mjs"), folder]),
  run("the guide's samples", [join(here, "guide.mjs"), folder]),
  run("types", [join(root, "node_modules/typescript/bin/tsc"), "--noEmit", "--strict", "--skipLibCheck", "false", "--module", "nodenext", "--target", "es2023", "--lib", "es2023,dom", join(folder, "types.ts")]),
]);
if (passed.every(Boolean)) await rm(folder, { recursive: true, force: true });
else console.log(`\nThe installed copy is in ${folder}`);
process.exitCode = passed.every(Boolean) ? 0 : 1;
