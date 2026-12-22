/// <reference lib="webworker" />
import { OcrEngineError, startEngine, type OcrEngine, type PageImage } from "./ocr-engine";
import { vendorUrl } from "../vendored";

/*
 * OCR worker: keeps text recognition off the page, which stays responsive
 * while a page is read. Messages in:  { type: "start", lang, base }
 *                                     { type: "read", id, image }
 * Messages out: { type: "ready" } | { type: "page", id, page }
 *               | { type: "error", id?, failure, message }
 * Cancelling terminates the worker.
 */

declare const self: DedicatedWorkerGlobalScope;

export type OcrRequest = { type: "start"; lang: string; base: string } | { type: "read"; id: number; image: PageImage };

let engine: OcrEngine | null = null;

const fail = (e: unknown, id?: number) => {
  const err = e instanceof OcrEngineError ? e : new OcrEngineError("failed", String(e));
  self.postMessage({ type: "error", id, failure: err.failure, message: err.message });
};

self.onmessage = async (event: MessageEvent<OcrRequest>) => {
  const msg = event.data;
  if (msg.type === "start") {
    try {
      engine = await startEngine(async (path) => {
        const res = await fetch(`${msg.base}${vendorUrl(path)}`);
        if (!res.ok) throw new Error(`${path} could not be loaded (${res.status}).`);
        return new Uint8Array(await res.arrayBuffer());
      }, msg.lang);
      self.postMessage({ type: "ready" });
    } catch (e) {
      fail(e);
    }
    return;
  }
  try {
    if (!engine) throw new OcrEngineError("engine", "The OCR engine isn't loaded.");
    self.postMessage({ type: "page", id: msg.id, page: engine.read(msg.image) });
  } catch (e) {
    fail(e, msg.id);
  }
};
