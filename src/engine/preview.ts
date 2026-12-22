import { ToolError, deserializeError } from "./errors";
import type { PreviewRequest, PreviewResponse } from "./preview.worker";
import { decodeBitmap, sniffImage } from "./util/image";
import type { InputFile } from "./types";

/* Pictures of the chosen file for the editors. Nothing here changes the file. */

/** A picture to edit on. `width` and `height` are the file's own: pixels, or points for a page. */
export interface Picture {
  bitmap: ImageBitmap;
  width: number;
  height: number;
}

export interface PdfPreview {
  pages: number;
  /** Draws page `index` (from 0) about `width` pixels wide. */
  page(index: number, width: number): Promise<Picture>;
  close(): void;
}

type Request<T> = T extends unknown ? Omit<T, "id"> : never;

export async function openPreview(file: InputFile, password?: string): Promise<PdfPreview> {
  const worker = new Worker(new URL("./preview.worker.ts", import.meta.url), { type: "module", name: "tools-preview" });
  const waiting = new Map<number, { resolve: (m: PreviewResponse) => void; reject: (e: Error) => void }>();
  let next = 1;
  const close = () => {
    worker.terminate();
    for (const w of waiting.values()) w.reject(new ToolError("cancelled", "Preview closed."));
    waiting.clear();
  };
  worker.onmessage = ({ data }: MessageEvent<PreviewResponse>) => {
    const w = waiting.get(data.id);
    waiting.delete(data.id);
    if (data.type === "error") w?.reject(deserializeError(data.error));
    else w?.resolve(data);
  };
  worker.onerror = () => {
    for (const w of waiting.values()) w.reject(new ToolError("damaged", "Tools couldn't show this PDF."));
    waiting.clear();
  };
  const ask = <T extends PreviewResponse["type"]>(m: Request<PreviewRequest>, transfer: Transferable[] = []) =>
    new Promise<Extract<PreviewResponse, { type: T }>>((resolve, reject) => {
      const id = next++;
      waiting.set(id, { resolve: resolve as (m: PreviewResponse) => void, reject });
      worker.postMessage({ ...m, id }, transfer);
    });
  try {
    const bytes = file.bytes.slice();
    const { pages } = await ask<"opened">({ type: "open", bytes, password }, [bytes.buffer]);
    return { pages, page: (page, width) => ask<"drawn">({ type: "draw", page, width }), close };
  } catch (e) {
    close();
    throw e;
  }
}

/** Decodes an image for the screen: turned upright, and no larger than `max` pixels a side. */
export async function openPicture(file: InputFile, max = 1600): Promise<Picture> {
  const kind = sniffImage(file.bytes);
  if (!kind) throw new ToolError("unsupported", `“${file.name}” is not an image these tools can read. Use JPG, PNG, WebP, GIF, BMP, TIFF or AVIF.`);
  const full = await decodeBitmap(file.bytes, kind, file.name);
  const { width, height } = full;
  const scale = Math.min(1, max / Math.max(width, height));
  if (scale === 1) return { bitmap: full, width, height };
  const bitmap = await createImageBitmap(full, {
    resizeWidth: Math.max(1, Math.round(width * scale)),
    resizeHeight: Math.max(1, Math.round(height * scale)),
    resizeQuality: "medium",
  });
  full.close();
  return { bitmap, width, height };
}
