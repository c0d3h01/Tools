// Copies runtime assets that ship inside npm packages (pdf.js worker and
// data, OCR language data, qpdf wasm, document fonts) and Tools' own
// WebAssembly core and the fallback fonts it draws PDF pages with (both
// committed under vendor/) into public/vendor so the site serves them from
// its own origin. public/vendor is generated and is not committed.
import { cp, mkdir, readdir, rm, stat } from "node:fs/promises";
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

async function main() {
  await rm(out, { recursive: true, force: true });

  for (const file of ["tools-core.wasm", "tools-core-pdf.wasm", "tools-core-ocr.wasm"]) {
    await copy(join(root, "vendor", "tools-core", file), join(out, "tools-core", file));
  }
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
  console.log("vendor assets copied to public/vendor");
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
