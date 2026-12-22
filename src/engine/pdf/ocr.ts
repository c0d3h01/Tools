import { ToolError } from "../errors";
import { vendorUrl } from "../vendored";
import { OcrEngineError, startEngine, type OcrEngine, type OcrFailure, type OcrLoader, type OcrPage, type PageImage } from "./ocr-engine";

/*
 * Reads text in page images with Tools' own OCR engine. In the browser the
 * engine runs in its own worker (ocr.worker.ts), so the page stays
 * responsive and cancelling stops a page part-way. Unit tests, which have
 * no workers, run it in-process with files read from disk.
 */

export type { OcrLine, OcrPage, OcrWord } from "./ocr-engine";

let testLoader: OcrLoader | null = null;

/** Lets tests read the OCR module and language files from disk; the engine then runs in-process. */
export function setOcrLoader(fn: OcrLoader) {
  testLoader = fn;
}

export interface TextReader {
  /** Recognises the text in one page image. Its pixels are handed to the engine, so don't use `image.data` afterwards. */
  read(image: PageImage): Promise<OcrPage>;
  close(): void;
}

function asToolError(failure: OcrFailure): ToolError {
  switch (failure) {
    case "browser":
      return new ToolError("unsupported", "OCR needs a newer browser. Update your browser, then try again.");
    case "engine":
      return new ToolError("network", "Tools couldn't load its OCR engine. Check your connection, then reload the page and try again.");
    case "language":
      return new ToolError("network", "Tools couldn't load the language data for OCR. Check your connection, then try again.");
    case "too_large":
      return new ToolError("too_large", "This page is too large to read at that quality. Choose a lower render quality and try again.");
    default:
      return new ToolError("damaged", "Tools couldn't read the text on this page. Try a different render quality.");
  }
}

const cancelled = () => new ToolError("cancelled", "Cancelled.");

function inProcess(engine: OcrEngine): TextReader {
  return {
    async read(image) {
      try {
        return engine.read(image);
      } catch (e) {
        throw e instanceof OcrEngineError ? asToolError(e.failure) : e;
      }
    },
    close: () => engine.close(),
  };
}

type Reply = { type: "ready" } | { type: "page"; id: number; page: OcrPage } | { type: "error"; id?: number; failure: OcrFailure; message: string };

/** Starts the OCR engine for `lang` (such as "eng"). Aborting `signal` stops it, even mid-page. */
export async function openReader(lang: string, signal: AbortSignal): Promise<TextReader> {
  if (testLoader || typeof Worker === "undefined") {
    const load: OcrLoader =
      testLoader ??
      (async (path) => {
        const base = (globalThis as { TOOLS_ASSET_BASE?: string }).TOOLS_ASSET_BASE ?? "";
        const res = await fetch(`${base}${vendorUrl(path)}`);
        if (!res.ok) throw new Error(`${path} could not be loaded (${res.status}).`);
        return new Uint8Array(await res.arrayBuffer());
      });
    try {
      return inProcess(await startEngine(load, lang));
    } catch (e) {
      throw e instanceof OcrEngineError ? asToolError(e.failure) : e;
    }
  }

  const worker = new Worker(new URL("./ocr.worker.ts", import.meta.url), { type: "module", name: "tools-ocr" });
  const pending = new Map<number, { resolve: (p: OcrPage) => void; reject: (e: Error) => void }>();
  let ready: { resolve: () => void; reject: (e: Error) => void } | null = null;
  let stopped: Error | null = null;
  let next = 1;

  const stop = (error: Error) => {
    if (stopped) return;
    stopped = error;
    worker.terminate();
    ready?.reject(error);
    for (const p of pending.values()) p.reject(error);
    pending.clear();
    signal.removeEventListener("abort", onAbort);
  };
  const onAbort = () => stop(cancelled());
  signal.addEventListener("abort", onAbort);

  worker.onmessage = (event: MessageEvent<Reply>) => {
    const msg = event.data;
    if (msg.type === "ready") ready?.resolve();
    else if (msg.type === "page") {
      pending.get(msg.id)?.resolve(msg.page);
      pending.delete(msg.id);
    } else if (msg.id === undefined) stop(asToolError(msg.failure));
    else {
      pending.get(msg.id)?.reject(asToolError(msg.failure));
      pending.delete(msg.id);
    }
  };
  worker.onerror = () => stop(asToolError("engine"));

  if (signal.aborted) stop(cancelled());
  await new Promise<void>((resolve, reject) => {
    if (stopped) return reject(stopped);
    ready = { resolve, reject };
    const base = (globalThis as { TOOLS_ASSET_BASE?: string }).TOOLS_ASSET_BASE ?? location.origin;
    worker.postMessage({ type: "start", lang, base });
  });

  return {
    read(image) {
      if (stopped) return Promise.reject(stopped);
      const id = next++;
      return new Promise<OcrPage>((resolve, reject) => {
        pending.set(id, { resolve, reject });
        // Hand the pixels over rather than copy them: a 300 dpi page is about 33 MB.
        worker.postMessage({ type: "read", id, image }, [image.data.buffer as ArrayBuffer]);
      });
    },
    close: () => stop(cancelled()),
  };
}
