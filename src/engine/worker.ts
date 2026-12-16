/// <reference lib="webworker" />
import { loadCore } from "./core";
import { ToolError, serializeError } from "./errors";
import { WORKER_TOOLS } from "./registry";
import type { InputFile, ToolOptions, ToolResult } from "./types";

/*
 * Tool worker. Messages in:  { type: "run", id, tool, files, options, assets }
 *                            { type: "cancel", id }
 * Messages out: { type: "progress" | "done" | "error", id, ... }
 * Output bytes are transferred, not copied.
 */

declare const self: DedicatedWorkerGlobalScope;

export type WorkerRequest =
  | { type: "run"; id: number; tool: string; files: InputFile[]; options: ToolOptions; assets: Record<string, InputFile> }
  | { type: "cancel"; id: number };

export type WorkerResponse =
  | { type: "progress"; id: number; value?: number; label: string }
  | { type: "done"; id: number; result: ToolResult }
  | { type: "error"; id: number; error: ReturnType<typeof serializeError> };

const running = new Map<number, AbortController>();

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const msg = event.data;
  if (msg.type === "cancel") {
    running.get(msg.id)?.abort();
    return;
  }
  const controller = new AbortController();
  running.set(msg.id, controller);
  const post = (m: WorkerResponse, transfer: Transferable[] = []) => self.postMessage(m, transfer);
  try {
    const load = WORKER_TOOLS[msg.tool];
    if (!load) throw new ToolError("unsupported", `Unknown tool “${msg.tool}”.`);
    // Shared helpers such as bundle() call the Rust core synchronously.
    const [run] = await Promise.all([load(), loadCore()]);
    const result = await run(msg.files, msg.options, {
      signal: controller.signal,
      assets: msg.assets,
      progress: (p) => post({ type: "progress", id: msg.id, ...p }),
    });
    const transfer = [...new Set(result.files.map((f) => f.bytes.buffer as ArrayBuffer))];
    post({ type: "done", id: msg.id, result }, transfer);
  } catch (e) {
    post({ type: "error", id: msg.id, error: serializeError(controller.signal.aborted ? new ToolError("cancelled", "Cancelled.") : e) });
  } finally {
    running.delete(msg.id);
  }
};
