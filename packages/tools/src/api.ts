import { ToolError, invalid } from "../../../src/engine/errors";
import type { InputFile, Progress, ReportItem, ToolResult } from "../../../src/engine/types";
import { getTool } from "./catalog";
import { checkFileCount, engineOptions, resolveOptions } from "./options";

export { ToolError };
export { findTools, getTool, groups, listTools } from "./catalog";
export { optionsSchema } from "./schema";
export type { Progress, ReportItem, ToolResult };

export type FileInput = string | Uint8Array | ArrayBuffer | Blob | { name: string; type?: string; bytes: Uint8Array | ArrayBuffer };

export interface RunSettings {
  signal?: AbortSignal;
  onProgress?: (progress: Progress) => void;
}

/** The engine's own `runTool`, however it was loaded. */
export type EngineRun = (id: string, files: InputFile[], options: Record<string, unknown>, run: RunSettings & { assets: Record<string, InputFile> }) => Promise<ToolResult>;

/** A copy, so the engine never changes or takes over the caller's memory. */
const copy = (b: Uint8Array | ArrayBuffer) => new Uint8Array(b instanceof ArrayBuffer ? b.slice(0) : b);

async function readInput(input: FileInput, fallback: string, readPath: (path: string) => Promise<InputFile>): Promise<InputFile> {
  if (typeof input === "string") return readPath(input);
  if (input instanceof Uint8Array || input instanceof ArrayBuffer) return { name: fallback, type: "", bytes: copy(input) };
  if (typeof Blob !== "undefined" && input instanceof Blob) {
    return { name: (input as Blob & { name?: string }).name ?? fallback, type: input.type, bytes: new Uint8Array(await input.arrayBuffer()) };
  }
  if (input && typeof input === "object" && "name" in input && "bytes" in input && (input.bytes instanceof Uint8Array || input.bytes instanceof ArrayBuffer)) {
    return { name: input.name || fallback, type: input.type ?? "", bytes: copy(input.bytes) };
  }
  throw invalid("A file must be bytes, a Blob, or { name, bytes }.");
}

const EXTENSION = /\.[a-z0-9]+/i;

export function createRunTool(engine: () => Promise<EngineRun>, readPath: (path: string) => Promise<InputFile>) {
  return async function runTool(id: string, files: FileInput | readonly FileInput[] = [], options: Record<string, unknown> = {}, settings: RunSettings = {}): Promise<ToolResult> {
    const tool = getTool(id);
    if (!tool) throw invalid(`There is no tool \`${id}\`. listTools() has them all.`);
    const inputs = Array.isArray(files) ? (files as FileInput[]) : [files as FileInput];
    checkFileCount(tool, inputs.length);
    const resolved = engineOptions(tool, resolveOptions(tool, options), inputs.length);

    const extension = EXTENSION.exec(tool.accept.split(",")[0] ?? "")?.[0] ?? "";
    const name = (i: number) => `${inputs.length > 1 ? `file-${i + 1}` : "file"}${extension}`;
    const read = await Promise.all(inputs.map((f, i) => readInput(f, name(i), readPath)));
    const assets: Record<string, InputFile> = {};
    for (const f of tool.fields) {
      if (f.type !== "asset" || resolved[f.key] === undefined) continue;
      assets[f.key] = await readInput(resolved[f.key] as FileInput, f.key, readPath);
      delete resolved[f.key];
    }
    const run = await engine();
    try {
      return await run(id, read, resolved, { ...settings, assets });
    } catch (e) {
      // The browser engine is a separate file with its own copy of the class.
      if (e instanceof Error && e.name === "ToolError" && !(e instanceof ToolError)) throw new ToolError((e as ToolError).code, e.message);
      throw e;
    }
  };
}
