export type CoreValue = null | boolean | number | string | Uint8Array | CoreValue[] | { [key: string]: CoreValue | undefined };

export class CoreError extends Error {
  readonly kind: string;
  readonly details: Record<string, CoreValue>;
}

export interface Core {
  init(source: string | URL | Response | Uint8Array | ArrayBuffer | WebAssembly.Module): Promise<void>;
  ready(): boolean;
  call<T = CoreValue>(op: string, args?: { [key: string]: CoreValue | undefined }): T;
}

/** A separately loaded module, such as tools-core-pdf.wasm or tools-core-ocr.wasm. */
export function createCore(): Core;
export function init(source: string | URL | Response | Uint8Array | ArrayBuffer | WebAssembly.Module): Promise<void>;
export function ready(): boolean;
export function call<T = CoreValue>(op: string, args?: { [key: string]: CoreValue | undefined }): T;
export function encodeValue(v: CoreValue): Uint8Array;
export function decodeValue(bytes: Uint8Array): CoreValue;
