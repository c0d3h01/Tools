import { CoreError, call, init, ready, type CoreValue } from "../../vendor/tools-core/tools-core.js";
import { ToolError } from "./errors";

/*
 * Tools' own core, written in Rust and compiled to WebAssembly (the
 * tools-core repository). The compiled module is committed in
 * vendor/tools-core and served from /vendor/tools-core/ like the other engine
 * assets. Load it once with `loadCore()`; after that `core()` runs an
 * operation synchronously.
 */

export { CoreError };

type Source = Parameters<typeof init>[0];

let source: () => Source = () => {
  const base = (globalThis as { TOOLS_ASSET_BASE?: string }).TOOLS_ASSET_BASE ?? "";
  return `${base}/vendor/tools-core/tools-core.wasm`;
};

/** Lets tests load the module from disk instead of fetching it. */
export function setCoreSource(fn: () => Source) {
  source = fn;
}

/** Loads the core once. Every tool that uses it awaits this first. */
export function loadCore(): Promise<void> {
  if (ready()) return Promise.resolve();
  return init(source()).catch(() => {
    throw new ToolError("network", "Tools couldn't load its engine. Check your connection, then reload the page and try again.");
  });
}

/** Runs one core operation. Errors come back as `CoreError`s with a stable `kind`. */
export function core<T = CoreValue>(op: string, args: { [key: string]: CoreValue | undefined } = {}): T {
  return call<T>(op, args);
}

/** True when `e` is a core error of the given kind. */
export const isCoreError = (e: unknown, kind?: string): e is CoreError => e instanceof CoreError && (kind === undefined || e.kind === kind);
