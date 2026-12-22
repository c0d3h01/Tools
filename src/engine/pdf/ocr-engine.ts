import { CoreError, createCore } from "../../../core/js/tools-core.js";
import { moduleSource } from "../modules";

/*
 * Text recognition with Tools' own engine, the OCR module of the Rust core
 * (core/modules/tools-core-ocr.wasm). It reads the same language files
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

type Paragraph = OcrPage["blocks"][number]["paragraphs"][number];

const mean = (values: number[]) => (values.length ? values.reduce((a, b) => a + b, 0) / values.length : 0);

function surerLine(a: OcrLine, b: OcrLine): OcrLine {
  // Both languages find words in the same places, so each word can come from
  // the language that is surer of it. If they don't, take a whole line.
  if (a.words.length !== b.words.length) return a.confidence >= b.confidence ? a : b;
  const words = a.words.map((w, i) => (w.confidence >= b.words[i]!.confidence ? w : b.words[i]!));
  return { ...a, words, text: words.map((w) => w.text).join(" "), confidence: mean(words.map((w) => w.confidence)) };
}

/** One page read in two languages, as one page that keeps the surer reading of every word. */
export function surerPage(a: OcrPage, b: OcrPage): OcrPage {
  const shape = (p: OcrPage) => p.blocks.map((x) => x.paragraphs.map((y) => y.lines.length).join()).join("|");
  if (shape(a) !== shape(b)) return a.confidence >= b.confidence ? a : b;
  const blocks = a.blocks.map((block, i) => {
    const paragraphs = block.paragraphs.map((p, j): Paragraph => {
      const lines = p.lines.map((line, k) => surerLine(line, b.blocks[i]!.paragraphs[j]!.lines[k]!));
      return { ...p, lines, text: lines.map((l) => l.text).join("\n"), confidence: mean(lines.map((l) => l.confidence)) };
    });
    return { ...block, paragraphs, text: paragraphs.map((p) => p.text).join("\n\n"), confidence: mean(paragraphs.map((p) => p.confidence)) };
  });
  return { ...a, blocks, text: blocks.map((x) => `${x.text}\n`).join("\n"), confidence: mean(blocks.map((x) => x.confidence)) };
}

/** Starts the engine for `lang`: a code such as "eng", or several joined with "+" for a page that mixes them. */
export async function startEngine(load: OcrLoader, lang: string): Promise<OcrEngine> {
  const started = await Promise.allSettled(lang.split("+").map((code) => startLanguage(load, code)));
  const engines = started.flatMap((s) => (s.status === "fulfilled" ? [s.value] : []));
  const close = () => engines.forEach((e) => e.close());
  const failed = started.find((s) => s.status === "rejected");
  if (failed) {
    close();
    throw failed.reason;
  }
  return { read: (image) => engines.map((e) => e.read(image)).reduce(surerPage), close };
}

/** Loads the OCR module and one language file. */
async function startLanguage(load: OcrLoader, lang: string): Promise<OcrEngine> {
  if (!/^[a-z_]+$/.test(lang)) throw new OcrEngineError("language", `Unknown language “${lang}”.`);
  if (!supportsSimd()) throw new OcrEngineError("browser", "WebAssembly SIMD is not available.");
  const core = createCore();
  const [, language] = await Promise.all([
    core.init(moduleSource("ocr")).catch((e) => {
      throw new OcrEngineError("engine", String(e));
    }),
    load(`ocr/${lang}.traineddata.gz`).catch((e) => {
      throw new OcrEngineError("language", String(e));
    }),
  ]);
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
