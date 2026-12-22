/*
 * Builds the npm package from the site's own engine: `npm run sdk:build`
 * in the repository's root, after `npm run vendor`.
 *
 *   dist/node.js      library for Node, Bun and Deno
 *   dist/cli.js       the `tools` command, with the MCP server
 *   dist/browser.js   small library for web pages
 *   dist/engine/      what a web page loads from its own site: code, core, data
 *   docs/             tool guides, written from the catalog and committed
 */
import { chmod, cp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { dirname, join, relative } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build } from "esbuild";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const dist = join(here, "dist");
const src = (f) => join(here, "src", f);
const pkg = JSON.parse(await readFile(join(here, "package.json"), "utf8"));

/** Swaps the engine's few ties to the site: its server, its asset addresses and its bundler's imports. */
const ownHost = {
  name: "own-host",
  setup(b) {
    b.onLoad({ filter: /src\/engine\/api\.ts$/ }, async () => ({ contents: 'export { post } from "../../packages/tools/src/host/no-server";', loader: "ts", resolveDir: join(root, "src/engine") }));
    b.onLoad({ filter: /src\/engine\/vendored\.ts$/ }, () => ({ contents: 'export { vendorUrl } from "../../packages/tools/src/host/data-url";', loader: "ts", resolveDir: join(root, "src/engine") }));
    b.onResolve({ filter: /\.wasm\?url$/ }, (a) => ({ path: a.path.replace(/^.*\//, "").replace("?url", ""), namespace: "core-url" }));
    b.onLoad({ filter: /.*/, namespace: "core-url" }, (a) => ({ contents: `export default new URL("./core/${a.path}", import.meta.url).href;` }));
    b.onLoad({ filter: /src\/engine\/(client|pdf\/ocr)\.ts$/ }, async (a) => ({ contents: (await readFile(a.path, "utf8")).replace(/new URL\("\.\/([\w.]+)\.ts", import\.meta\.url\)/g, 'new URL("./$1.js", import.meta.url)'), loader: "ts" }));
  },
};

/** qpdf's loader mentions Node's modules in a branch that browsers never run. */
const noNodeModules = {
  name: "no-node-modules",
  setup(b) {
    b.onResolve({ filter: /^(fs|path)$/ }, (a) => ({ path: a.path, namespace: "empty" }));
    b.onLoad({ filter: /.*/, namespace: "empty" }, () => ({ contents: "" }));
  },
};

const common = { bundle: true, format: "esm", target: "es2022", legalComments: "linked", logLevel: "warning", plugins: [ownHost], absWorkingDir: root };

await rm(dist, { recursive: true, force: true });

const [, browser] = await Promise.all([
  build({
    ...common,
    entryPoints: { node: src("node.ts"), cli: src("cli.ts") },
    outdir: dist,
    platform: "node",
    target: "node22",
    splitting: true,
    // Chunks stay next to the entry files, so import.meta.url is dist/ in all of them.
    chunkNames: "node-[hash]",
    external: Object.keys(pkg.dependencies).flatMap((d) => [d, `${d}/*`]),
    inject: [src("host/canvas.ts"), src("host/dom.ts")],
    define: { __VERSION__: JSON.stringify(pkg.version), Worker: "undefined" },
    // Bundled CommonJS code, if any, asks for Node's own modules.
    banner: { js: 'import { createRequire as __toolsRequire } from "node:module"; const require = __toolsRequire(import.meta.url);' },
  }),
  build({
    ...common,
    entryPoints: { engine: src("engine.ts"), worker: join(root, "src/engine/worker.ts"), "ocr.worker": join(root, "src/engine/pdf/ocr.worker.ts") },
    outdir: join(dist, "engine"),
    platform: "browser",
    plugins: [ownHost, noNodeModules],
    minify: true,
    splitting: true,
    chunkNames: "chunk-[hash]",
    metafile: true,
  }),
  build({ ...common, entryPoints: { browser: src("browser.ts") }, outdir: dist, platform: "browser" }),
]);
await chmod(join(dist, "cli.js"), 0o755);
const cli = await readFile(join(dist, "cli.js"), "utf8");
await writeFile(join(dist, "cli.js"), `#!/usr/bin/env node\n${cli}`);

/* The core and the data files. Large optional ones stay out: see node.ts. */
const vendor = join(root, "public", "vendor");
const folders = JSON.parse(await readFile(join(vendor, "folders.json"), "utf8"));
const engine = join(dist, "engine");
await mkdir(join(engine, "core"), { recursive: true });
for (const f of await readdir(join(root, "core", "modules"))) if (f.endsWith(".wasm")) await cp(join(root, "core", "modules", f), join(engine, "core", f));
await cp(join(vendor, folders.pdfjs), join(engine, "data", "pdfjs"), { recursive: true });
await cp(join(vendor, folders.qpdf), join(engine, "data", "qpdf"), { recursive: true });
await cp(join(vendor, folders.fonts), join(engine, "data", "fonts"), { recursive: true, filter: (f) => !/NotoSans(SC|JP|KR)-/.test(f) });
await cp(join(root, "vendor", "fonts", "liberation", "LICENSE"), join(engine, "data", "fonts", "liberation", "LICENSE"));
await cp(join(root, "node_modules", "@expo-google-fonts", "noto-sans", "LICENSE"), join(engine, "data", "fonts", "OFL.txt"));
await mkdir(join(engine, "data", "ocr"));
await cp(join(vendor, folders.ocr, "eng.traineddata.gz"), join(engine, "data", "ocr", "eng.traineddata.gz"));

/* Types and guides, from the catalog. */
await build({ ...common, entryPoints: [src("generate.ts")], outfile: join(dist, "generate.mjs"), platform: "node" });
const { docs, optionTypes } = await import(pathToFileURL(join(dist, "generate.mjs")).href);
await rm(join(dist, "generate.mjs"));
const shared = `${optionTypes()}\n${await readFile(join(here, "types.template.ts"), "utf8")}`;
await writeFile(join(dist, "types.d.ts"), shared);
await writeFile(
  join(dist, "browser.d.ts"),
  `export * from "./types.js";\n\n/** Where the app serves the engine folder. The default is /tools-engine/. It must be on the page's own origin. */\nexport function configure(settings: { engine: string }): void;\n/** Starts loading what a tool needs, so its first run starts sooner. */\nexport function warmTool(tool: string): Promise<void>;\n`,
);
await writeFile(
  join(dist, "node.d.ts"),
  `import type { OutputFile, ToolResult } from "./types.js";\nexport * from "./types.js";\n\nexport interface SaveSettings {\n  /** Save only the ZIP, when a tool made several files. By default the ZIP is left out. */\n  zip?: boolean;\n}\n/** The files of a result worth saving: without the ZIP that repeats them, or only that ZIP. */\nexport function resultFiles(result: ToolResult, settings?: SaveSettings): OutputFile[];\n/** Saves a result's files and returns their paths. An existing file is never replaced: the new one gets a number. */\nexport function saveFiles(result: ToolResult, folder?: string, settings?: SaveSettings): Promise<string[]>;\n/** Copies the browser engine into a folder that a website or app serves. */\nexport function copyBrowserFiles(folder: string): Promise<{ folder: string; languages: string[]; fonts: string[] }>;\nexport const LANGUAGES: string[];\n`,
);
// docs/integrating.md is written by hand.
await rm(join(here, "docs", "tools"), { recursive: true, force: true });
for (const [file, text] of Object.entries(docs())) {
  await mkdir(dirname(join(here, "docs", file)), { recursive: true });
  await writeFile(join(here, "docs", file), text);
}
for (const f of ["LICENSE", "THIRD_PARTY_NOTICES.md"]) await cp(join(root, f), join(here, f));
const code = Object.entries(browser.metafile.outputs).filter(([f]) => f.endsWith(".js"));
console.log(`built ${relative(root, dist)}: ${code.length} browser files, ${Math.round(code.reduce((n, [, o]) => n + o.bytes, 0) / 1024)} KB of code`);
