import { readFileSync } from "node:fs";
import { loadCore, setCoreSource } from "~/engine/core";
import { setDrawLoader } from "~/engine/pdf/draw";
import { setOcrLoader } from "~/engine/pdf/ocr";

// Tools' Rust core, read from the committed build instead of fetched.
setCoreSource(() => readFileSync(new URL("../../vendor/tools-core/tools-core.wasm", import.meta.url)));
await loadCore();

// The PDF drawing module and its fallback fonts, also committed under vendor/.
setDrawLoader(async (path) => new Uint8Array(readFileSync(new URL(`../../vendor/${path}`, import.meta.url))));

// The OCR module, and the language files that `npm run vendor` copies from
// @tesseract.js-data into public/vendor/ocr.
setOcrLoader(async (path) =>
  new Uint8Array(readFileSync(new URL(path.startsWith("ocr/") ? `../../public/vendor/${path}` : `../../vendor/${path}`, import.meta.url))),
);
