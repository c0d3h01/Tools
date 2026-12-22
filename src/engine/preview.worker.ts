/// <reference lib="webworker" />
import { serializeError } from "./errors";
import { openDrawing, type PdfDrawing } from "./pdf/draw";

/*
 * Draws pages for the editors with the Rust renderer, off the main thread so
 * dragging stays smooth. One worker holds one document; closing the preview
 * ends the worker.
 */

declare const self: DedicatedWorkerGlobalScope;

export type PreviewRequest =
  | { id: number; type: "open"; bytes: Uint8Array; password?: string }
  | { id: number; type: "draw"; page: number; width: number };

export type PreviewResponse =
  | { id: number; type: "opened"; pages: number }
  | { id: number; type: "drawn"; bitmap: ImageBitmap; width: number; height: number }
  | { id: number; type: "error"; error: ReturnType<typeof serializeError> };

let drawing: PdfDrawing | null = null;

self.onmessage = async ({ data }: MessageEvent<PreviewRequest>) => {
  const post = (m: PreviewResponse, transfer: Transferable[] = []) => self.postMessage(m, transfer);
  try {
    if (data.type === "open") {
      drawing = await openDrawing(data.bytes, data.password);
      post({ id: data.id, type: "opened", pages: drawing.pages });
      return;
    }
    const { width, height } = drawing!.size(data.page);
    const image = await drawing!.pixels(data.page, (72 * data.width) / width);
    const pixels = new Uint8ClampedArray(image.data.buffer as ArrayBuffer, image.data.byteOffset, image.data.byteLength);
    const bitmap = await createImageBitmap(new ImageData(pixels, image.width, image.height));
    post({ id: data.id, type: "drawn", bitmap, width, height }, [bitmap]);
  } catch (e) {
    post({ id: data.id, type: "error", error: serializeError(e) });
  }
};
