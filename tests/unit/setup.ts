import { readFileSync } from "node:fs";
import { loadCore, setCoreSource } from "~/engine/core";
import { setDrawLoader } from "~/engine/pdf/draw";
import { setOcrLoader } from "~/engine/pdf/ocr";

// Tools' Rust core, read from the committed build instead of fetched.
setCoreSource(() => readFileSync(new URL("../../core/modules/tools-core.wasm", import.meta.url)));
await loadCore();

/** Where a file the site serves from /vendor/ is kept in the repository. */
const onDisk = (path: string) =>
  path.startsWith("tools-core/") ? path.replace("tools-core/", "../../core/modules/") : path.startsWith("ocr/") ? `../../public/vendor/${path}` : `../../vendor/${path}`;
const read = async (path: string) => new Uint8Array(readFileSync(new URL(onDisk(path), import.meta.url)));

// The PDF drawing module and its fallback fonts.
setDrawLoader(read);

// The OCR module, and the language files that `npm run vendor` copies from
// @tesseract.js-data into public/vendor/ocr.
setOcrLoader(read);
