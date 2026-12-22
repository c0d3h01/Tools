import { createRequire } from "node:module";
import type * as Napi from "@napi-rs/canvas";
import { ToolError } from "../../../../src/engine/errors";

/*
 * The browser's canvas for Node, backed by @napi-rs/canvas. The build points
 * the engine's own uses of these names here, so nothing is added to the
 * globals of the app that uses the package.
 */

let loaded: typeof Napi | null = null;
function napi(): typeof Napi {
  try {
    return (loaded ??= createRequire(import.meta.url)("@napi-rs/canvas") as typeof Napi);
  } catch {
    throw new ToolError("unsupported", "This tool needs @napi-rs/canvas, which has no build for this system or wasn't installed. Run: npm install @napi-rs/canvas");
  }
}

type Encoding = { type?: string; quality?: number };

function make(width: number, height: number) {
  const canvas = napi().createCanvas(width, height);
  return Object.assign(canvas, {
    async convertToBlob({ type = "image/png", quality }: Encoding = {}) {
      const percent = Math.round((quality ?? 0.92) * 100);
      const bytes = type === "image/jpeg" ? await canvas.encode("jpeg", percent) : type === "image/webp" ? await canvas.encode("webp", percent) : await canvas.encode("png");
      return new Blob([new Uint8Array(bytes)], { type });
    },
    close() {},
  });
}

export const OffscreenCanvas = function (width: number, height: number) {
  return make(width, height);
} as unknown as typeof globalThis.OffscreenCanvas;

export const ImageData = function (data: Uint8ClampedArray, width: number, height: number) {
  return new (napi().ImageData)(data, width, height);
} as unknown as typeof globalThis.ImageData;

export async function createImageBitmap(source: Blob | Napi.ImageData) {
  if (source instanceof Blob) {
    const image = await napi().loadImage(Buffer.from(await source.arrayBuffer()));
    const canvas = make(image.width, image.height);
    canvas.getContext("2d").drawImage(image, 0, 0);
    return canvas;
  }
  const canvas = make(source.width, source.height);
  canvas.getContext("2d").putImageData(source, 0, 0);
  return canvas;
}
