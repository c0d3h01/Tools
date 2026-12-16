import { CoreError, createCore } from "../../../vendor/tools-core/tools-core.js";

/*
 * Text recognition with Tools' own engine, the OCR module of the Rust core
 * (vendor/tools-core/tools-core-ocr.wasm). It reads the same language files
 * the site has always served (`/vendor/ocr/<lang>.traineddata.gz`). This
 * file has no DOM code: the OCR worker runs it in the browser and unit tests
 * run it directly in Node.
 */

export type OcrLoader = (path: string) => Promise<Uint8Array>;

export interface OcrBox {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface OcrWord {
  text: string;
  /** Pixels; right and bottom edges excluded. */
  bbox: OcrBox;
  /** 0 to 100. */
  confidence: number;
  rtl: boolean;
}

export interface OcrLine {
  text: string;
  bbox: OcrBox;
  /** From the left end of the line to the right end. */
  baseline: OcrBox;
  confidence: number;
  rtl: boolean;
  words: OcrWord[];
}

export interface OcrPage {
  width: number;
  height: number;
  /** All the text, a line per line and a blank line between paragraphs. */
  text: string;
  confidence: number;
  blocks: { text: string; bbox: OcrBox; confidence: number; paragraphs: { text: string; bbox: OcrBox; confidence: number; lines: OcrLine[] }[] }[];
}

export interface PageImage {
  width: number;
  height: number;
  /** RGBA, row by row. */
  data: Uint8Array;
}

/** Why the engine couldn't start or read a page, for the caller to word. */
export type OcrFailure = "browser" | "engine" | "language" | "too_large" | "failed";

/** A tiny module using a SIMD instruction; browsers without WebAssembly SIMD reject it. */
const SIMD_PROBE = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253, 15, 253, 98, 11]);

/** True when this browser can run the OCR module, which needs WebAssembly SIMD. */
export function supportsSimd(): boolean {
  try {
    return typeof WebAssembly === "object" && WebAssembly.validate(SIMD_PROBE);
  } catch {
    return false;
  }
}

export class OcrEngineError extends Error {
  constructor(
    readonly failure: OcrFailure,
    message: string,
  ) {
    super(message);
    this.name = "OcrEngineError";
  }
}

function failure(e: unknown): OcrEngineError {
  if (e instanceof OcrEngineError) return e;
  if (e instanceof CoreError) {
    if (e.kind === "ocr_bad_language" || e.kind === "ocr_unsupported_language") return new OcrEngineError("language", e.message);
    if (e.kind === "ocr_too_large") return new OcrEngineError("too_large", e.message);
  }
  return new OcrEngineError("failed", e instanceof Error ? e.message : String(e));
}

export interface OcrEngine {
  read(image: PageImage): OcrPage;
  close(): void;
}

/** Loads the OCR module and the language file `lang` (such as "eng"). */
export async function startEngine(load: OcrLoader, lang: string): Promise<OcrEngine> {
  if (!/^[a-z_]+$/.test(lang)) throw new OcrEngineError("language", `Unknown language “${lang}”.`);
  if (!supportsSimd()) throw new OcrEngineError("browser", "WebAssembly SIMD is not available.");
  const core = createCore();
  const [module, language] = await Promise.all([
    load("tools-core/tools-core-ocr.wasm").catch((e) => {
      throw new OcrEngineError("engine", String(e));
    }),
    load(`ocr/${lang}.traineddata.gz`).catch((e) => {
      throw new OcrEngineError("language", String(e));
    }),
  ]);
  await core.init(module).catch((e) => {
    throw new OcrEngineError("engine", String(e));
  });
  let handle: number;
  try {
    ({ handle } = core.call<{ handle: number }>("ocr.load", { bytes: language }));
  } catch (e) {
    throw failure(e);
  }
  let open = true;
  return {
    read(image) {
      if (!open) throw new OcrEngineError("failed", "The OCR engine was closed.");
      try {
        return core.call<OcrPage>("ocr.recognize", { handle, width: image.width, height: image.height, data: image.data });
      } catch (e) {
        throw failure(e);
      }
    },
    close() {
      if (open) core.call("ocr.close", { handle });
      open = false;
    },
  };
}
