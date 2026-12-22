import { readFileSync } from "node:fs";
import { loadCore } from "~/engine/core";
import { setModuleSource, type ModuleName } from "~/engine/modules";
import { setDrawLoader } from "~/engine/pdf/draw";
import { setOcrLoader } from "~/engine/pdf/ocr";
import { vendorUrl } from "~/engine/vendored";

const read = (path: string) => new Uint8Array(readFileSync(new URL(`../../${path}`, import.meta.url)));

// Tools' Rust core, read from the committed build instead of fetched.
const MODULES: Record<ModuleName, string> = { core: "tools-core.wasm", pdf: "tools-core-pdf.wasm", ocr: "tools-core-ocr.wasm" };
setModuleSource((name) => read(`core/modules/${MODULES[name]}`));
await loadCore();

// Fallback fonts for drawing PDF pages, committed under vendor/.
setDrawLoader(async (path) => read(`vendor/${path}`));

// Language files that `npm run vendor` copies from @tesseract.js-data.
setOcrLoader(async (path) => read(`public${vendorUrl(path)}`));
