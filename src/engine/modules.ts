import coreUrl from "../../core/modules/tools-core.wasm?url";
import ocrUrl from "../../core/modules/tools-core-ocr.wasm?url";
import pdfUrl from "../../core/modules/tools-core-pdf.wasm?url";
import type { ModuleSource } from "../../core/js/tools-core.js";

/*
 * Where the Rust core's WebAssembly modules come from. The build gives each
 * file a name that contains a hash of its contents, so a page always gets the
 * modules its own JavaScript was built with, and browsers can keep them, and
 * their compiled code, for good.
 */

export type ModuleName = "core" | "pdf" | "ocr";

const URLS: Record<ModuleName, string> = { core: coreUrl, pdf: pdfUrl, ocr: ocrUrl };

let source = (name: ModuleName): ModuleSource => URLS[name];

export const moduleSource = (name: ModuleName): ModuleSource => source(name);

/** Lets tests read the modules from disk instead of fetching them. */
export function setModuleSource(fn: (name: ModuleName) => ModuleSource) {
  source = fn;
}
