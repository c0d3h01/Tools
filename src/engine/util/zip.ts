import { core } from "../core";

/*
 * ZIP archives through the Rust core (crates/zip in tools-core). The core must
 * be loaded first; the worker and the main-thread runner load it before any
 * tool runs.
 */

export type ZipInput = { name: string; bytes: Uint8Array; level: number };
export type ZipFile = { path: string; bytes: Uint8Array };

/** Formats that are already compressed; deflating them again only costs time. */
export const PRECOMPRESSED = /\.(jpe?g|png|webp|gif|avif|heic|jp2|mp[34]|m4a|mov|zip|gz|7z|rar|docx|xlsx|pptx|pdf|woff2?)$/i;

function now(): number[] {
  const d = new Date();
  return [d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getHours(), d.getMinutes(), d.getSeconds()];
}

/** Builds a ZIP. Names must be unique; `level` is 0 (store) to 9. */
export function zipBytes(entries: ZipInput[]): Uint8Array {
  return core<Uint8Array>("zip.build", { entries, time: now() });
}

/** Unpacks a ZIP's files (folders left out). Throws CoreError with a `zip_*` kind. */
export function unzipBytes(bytes: Uint8Array, limits: { maxFiles?: number; maxTotal?: number; skipJunk?: boolean } = {}): ZipFile[] {
  return core<ZipFile[]>("zip.extract", { bytes, ...limits });
}
