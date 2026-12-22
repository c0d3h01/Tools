import { readFileSync, realpathSync } from "node:fs";
import { cp, mkdir, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { runTool as engineRun } from "../../../src/engine/client";
import { setFontLoader } from "../../../src/engine/fonts";
import { setModuleSource } from "../../../src/engine/modules";
import { setDrawLoader } from "../../../src/engine/pdf/draw";
import { setOcrLoader } from "../../../src/engine/pdf/ocr";
import { setPdfjs } from "../../../src/engine/pdf/pdfjs";
import { setQpdfLoader } from "../../../src/engine/tools/images";
import type { InputFile, ToolResult } from "../../../src/engine/types";
import { ToolError, createRunTool, getTool } from "./api";

export * from "./api";

/*
 * Tools for Node, Bun and Deno. The engine runs in this process and reads
 * everything it needs from this package or from packages installed next to it.
 */

/** dist/, whichever file of it this code ended up in. */
const dist = dirname(fileURLToPath(import.meta.url));
const engineFolder = join(dist, "engine");
const here = createRequire(import.meta.url);
const app = createRequire(pathToFileURL(join(process.cwd(), "index.js")));

/** A file of an npm package, looked for next to this package and then in the app's folder. */
function packageFile(name: string, file: string): string | null {
  for (const from of [here, app]) {
    try {
      return join(dirname(from.resolve(`${name}/package.json`)), file);
    } catch {}
  }
  return null;
}

/** Large fonts for Chinese, Japanese and Korean: installed only by those who need them. */
const EXTRA_FONTS: Record<string, string> = { NotoSansSC: "noto-sans-sc", NotoSansJP: "noto-sans-jp", NotoSansKR: "noto-sans-kr" };
export const LANGUAGES = ["ara", "chi_sim", "deu", "eng", "fra", "hin", "ita", "jpn", "kor", "mar", "nld", "por", "rus", "spa", "tur"];

function fontPath(file: string): string {
  const [face, weight] = file.replace(".ttf", "").split("-") as [string, string];
  const name = EXTRA_FONTS[face];
  if (!name) return join(engineFolder, "data", "fonts", file);
  const style = weight === "700" ? "700Bold" : "400Regular";
  const path = packageFile(`@expo-google-fonts/${name}`, join(style, `${face}_${style}.ttf`));
  if (!path) throw new ToolError("unsupported", `This document has text that needs a font which isn't installed. Run: npm install @expo-google-fonts/${name}`);
  return path;
}

function languagePath(code: string): string {
  if (code === "eng") return join(engineFolder, "data", "ocr", "eng.traineddata.gz");
  const path = packageFile(`@tesseract.js-data/${code}`, join("4.0.0_best_int", `${code}.traineddata.gz`));
  if (!path) throw new ToolError("unsupported", `Reading this language needs its data file. Run: npm install @tesseract.js-data/${code}`);
  return path;
}

const bytes = async (path: string) => new Uint8Array(await readFile(path));

let ready = false;
function setUp() {
  if (ready) return;
  ready = true;
  setModuleSource((name) => new Uint8Array(readFileSync(join(engineFolder, "core", `${name === "core" ? "tools-core" : `tools-core-${name}`}.wasm`))));
  setDrawLoader((path) => bytes(join(engineFolder, "data", path)));
  setFontLoader(async (file) => bytes(fontPath(file)));
  setOcrLoader((path) => bytes(languagePath(basename(path, ".traineddata.gz"))));
  setPdfjs(async () => (await import("pdfjs-dist/legacy/build/pdf.mjs")) as never, `${join(engineFolder, "data", "pdfjs")}/`);
  setQpdfLoader(async () => {
    const start = (await import("@neslinesli93/qpdf-wasm")).default as unknown as (o: object) => Promise<never>;
    return start({ wasmBinary: await readFile(join(engineFolder, "data", "qpdf", "qpdf.wasm")), noInitialRun: true, print: () => {}, printErr: () => {} });
  });
}

async function readPath(path: string): Promise<InputFile> {
  try {
    return { name: basename(path), type: "", bytes: await bytes(path) };
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    throw new ToolError("invalid_input", code === "ENOENT" ? `There is no file at ${path}.` : code === "EISDIR" ? `${path} is a folder. Give the files in it instead.` : `${path} could not be read (${code ?? "unknown error"}).`);
  }
}

/** Runs a tool on this machine. Files are paths, bytes, Blobs or { name, bytes }. */
export const runTool = createRunTool(async () => {
  setUp();
  return (id, files, options, run) => {
    // Say which package to install, instead of the engine's advice for a browser.
    if (id === "ocr") String(options.language ?? "eng").split("+").forEach(languagePath);
    return engineRun(id, files, options, run);
  };
}, readPath);

export interface SaveSettings {
  /** The ZIP that some tools add when there are several files: leave it out (the default), or save only it. */
  zip?: boolean;
}

/** The files of a result worth saving: without the ZIP that repeats them, or only that ZIP. */
export function resultFiles(result: ToolResult, { zip = false }: SaveSettings = {}) {
  const bundle = result.files.filter((f) => f.bundle);
  if (zip && bundle.length) return bundle;
  return result.files.filter((f) => !f.bundle);
}

/** Saves a result's files in `folder` and returns their paths. An existing file is never replaced: the new one gets a number. */
export async function saveFiles(result: ToolResult, folder = ".", settings: SaveSettings = {}): Promise<string[]> {
  await mkdir(folder, { recursive: true });
  const saved: string[] = [];
  for (const f of resultFiles(result, settings)) {
    const name = basename(f.name.replaceAll("\\", "/")) || "file";
    for (let n = 1; ; n++) {
      const path = resolve(folder, n === 1 ? name : name.replace(/(\.[^.]+)?$/, `-${n}$1`));
      try {
        await writeFile(path, f.bytes, { flag: "wx" });
        saved.push(path);
        break;
      } catch (e) {
        if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      }
    }
  }
  return saved;
}

/**
 * Copies the browser engine into a folder that a website or app serves.
 * English OCR and the Latin, Arabic and Devanagari fonts are always included;
 * other languages and the Chinese, Japanese and Korean fonts are included when their packages are installed.
 */
export async function copyBrowserFiles(folder: string): Promise<{ folder: string; languages: string[]; fonts: string[] }> {
  await cp(realpathSync(engineFolder), folder, { recursive: true });
  // For pages without a bundler: import { runTool } from "/tools-engine/tools.js"
  await cp(join(dist, "browser.js"), join(folder, "tools.js"));
  const languages = ["eng"];
  for (const code of LANGUAGES) {
    const path = code === "eng" ? null : packageFile(`@tesseract.js-data/${code}`, join("4.0.0_best_int", `${code}.traineddata.gz`));
    if (!path) continue;
    await cp(path, join(folder, "data", "ocr", `${code}.traineddata.gz`));
    languages.push(code);
  }
  const fonts: string[] = [];
  for (const [face, name] of Object.entries(EXTRA_FONTS)) {
    if (!packageFile(`@expo-google-fonts/${name}`, "package.json")) continue;
    for (const weight of ["400", "700"]) await cp(fontPath(`${face}-${weight}.ttf`), join(folder, "data", "fonts", `${face}-${weight}.ttf`));
    fonts.push(face);
  }
  return { folder: resolve(folder), languages, fonts };
}

export { getTool };
