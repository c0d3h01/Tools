import { ToolError, createRunTool, type EngineRun } from "./api";

export * from "./api";

/*
 * Tools for web pages and web views. This file is small and safe to import
 * anywhere, including while a page is rendered on a server. The engine is
 * loaded on the first run from a folder the app serves itself, which
 * `tools assets <folder>` creates. That keeps its workers, WebAssembly and
 * data files out of the app's bundler.
 */

let folder = "/tools-engine/";

/** Where the app serves the engine folder. The default is /tools-engine/. It must be on the page's own origin. */
export function configure({ engine }: { engine: string }) {
  folder = engine.endsWith("/") ? engine : `${engine}/`;
}

type EngineModule = { runTool: EngineRun; warmTool: (id: string) => void };
const loaded = new Map<string, Promise<EngineModule>>();

function load(): Promise<EngineModule> {
  if (typeof document === "undefined") throw new ToolError("unsupported", "Run tools in the browser, after the page has loaded.");
  const address = new URL("engine.js", new URL(folder, document.baseURI)).href;
  let engine = loaded.get(address);
  if (!engine) {
    engine = (import(/* @vite-ignore */ /* webpackIgnore: true */ /* turbopackIgnore: true */ address) as Promise<EngineModule>).catch(() => {
      loaded.delete(address);
      throw new ToolError("network", `The Tools engine isn't at ${address}. Create its folder with “npx @c0d3h01/tools assets <folder>”, and pass its address to configure().`);
    });
    loaded.set(address, engine);
  }
  return engine;
}

/** Runs a tool in this browser. Files are Files, Blobs, bytes or { name, bytes }. */
export const runTool = createRunTool(
  async () => (await load()).runTool,
  () => Promise.reject(new ToolError("invalid_input", "In a browser a file must be a File, a Blob or bytes, not a path.")),
);

/** Starts loading what a tool needs, so its first run starts sooner. */
export async function warmTool(id: string): Promise<void> {
  (await load()).warmTool(id);
}
