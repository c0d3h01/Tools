import { CoreError, call, init, ready, type CoreValue } from "../../core/js/tools-core.js";
import { ToolError } from "./errors";
import { moduleSource } from "./modules";

/*
 * Tools' own core, written in Rust and compiled to WebAssembly. The source is
 * in core/ and the compiled modules are committed in core/modules. Load it
 * once with `loadCore()`; after that `core()` runs an operation synchronously.
 */

export { CoreError };

/** Loads the core once. Every tool that uses it awaits this first. */
export function loadCore(): Promise<void> {
  if (ready()) return Promise.resolve();
  return init(moduleSource("core")).catch(() => {
    throw new ToolError("network", "Tools couldn't load its engine. Check your connection, then reload the page and try again.");
  });
}

/** Runs one core operation. Errors come back as `CoreError`s with a stable `kind`. */
export function core<T = CoreValue>(op: string, args: { [key: string]: CoreValue | undefined } = {}): T {
  return call<T>(op, args);
}

/** True when `e` is a core error of the given kind. */
export const isCoreError = (e: unknown, kind?: string): e is CoreError => e instanceof CoreError && (kind === undefined || e.kind === kind);
