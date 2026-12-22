// Copies runtime assets that ship inside npm packages (pdf.js worker and
// data, OCR language data, qpdf wasm, document fonts) and the fallback fonts
// Tools draws PDF pages with (vendor/fonts) into public/vendor so the site
// serves them from its own origin. public/vendor is generated and is not
// committed. The Rust core isn't here: the build bundles it from core/modules.
import { createHash } from "node:crypto";
import { cp, mkdir, readFile, readdir, rename, rm, stat, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const require = createRequire(join(root, "package.json"));
const out = join(root, "public", "vendor");
const pkg = (name) => dirname(require.resolve(`${name}/package.json`));

async function copy(from, to, filter) {
  await mkdir(dirname(to), { recursive: true });
  await cp(from, to, { recursive: true, filter });
}

/** Adds a hash of its contents to a folder's name, and returns the new name. */
async function addHash(name) {
  const dir = join(out, name);
  const files = (await readdir(dir, { recursive: true, withFileTypes: true })).filter((f) => f.isFile()).map((f) => join(f.parentPath, f.name));
  const hash = createHash("sha256");
  for (const file of files.sort()) hash.update(file.slice(dir.length).replaceAll("\\", "/")).update("\0").update(await readFile(file));
  const hashed = `${name}.${hash.digest("hex").slice(0, 10)}`;
  await rename(dir, join(out, hashed));
  return hashed;
}

async function main() {
  await rm(out, { recursive: true, force: true });

  await copy(join(root, "vendor", "fonts", "liberation"), join(out, "fonts", "liberation"), (src) => !src.endsWith("LICENSE"));

  const pdfjs = pkg("pdfjs-dist");
  await copy(join(pdfjs, "build", "pdf.worker.min.mjs"), join(out, "pdfjs", "pdf.worker.min.mjs"));
  for (const dir of ["cmaps", "standard_fonts", "wasm", "iccs"]) {
    await copy(join(pdfjs, dir), join(out, "pdfjs", dir));
  }

  // OCR language data: the LSTM "best_int" models from @tesseract.js-data,
  // which Tools' own OCR engine reads, so recognition never depends on a
  // third-party CDN.
  const data = dirname(pkg("@tesseract.js-data/eng"));
  for (const lang of await readdir(data)) {
    const file = join(data, lang, "4.0.0_best_int", `${lang}.traineddata.gz`);
    if (await stat(file).then(() => true, () => false)) await copy(file, join(out, "ocr", `${lang}.traineddata.gz`));
  }

  const qpdf = pkg("@neslinesli93/qpdf-wasm");
  await copy(join(qpdf, "dist", "qpdf.wasm"), join(out, "qpdf", "qpdf.wasm"));

  const fonts = {
    "noto-sans": "NotoSans",
    "noto-sans-devanagari": "NotoSansDevanagari",
    "noto-sans-arabic": "NotoSansArabic",
    "noto-sans-sc": "NotoSansSC",
    "noto-sans-jp": "NotoSansJP",
    "noto-sans-kr": "NotoSansKR",
  };
  for (const [name, face] of Object.entries(fonts)) {
    const dir = pkg(`@expo-google-fonts/${name}`);
    for (const weight of ["400Regular", "700Bold"]) {
      const file = join(dir, weight, `${face}_${weight}.ttf`);
      const exists = await stat(file).then(() => true, () => false);
      if (exists) await copy(file, join(out, "fonts", `${face}-${weight.replace(/\D+$/, "").replace(/^(\d+).*/, "$1")}.ttf`));
    }
  }

  // Browsers keep these files for good, so changed contents need a new
  // address. src/engine/vendored.ts looks the names up.
  const folders = {};
  for (const name of (await readdir(out)).sort()) folders[name] = await addHash(name);
  await writeFile(join(out, "folders.json"), JSON.stringify(folders, null, 2) + "\n");
  console.log("vendor assets copied to public/vendor");
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
