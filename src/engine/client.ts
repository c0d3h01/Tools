import { ToolError, deserializeError } from "./errors";
import { MAIN_TOOLS, WORKER_TOOLS, prepare } from "./registry";
import type { InputFile, Progress, ToolOptions, ToolResult } from "./types";
import type { WorkerRequest, WorkerResponse } from "./worker";

/*
 * Runs a tool from the page: in the tool worker when it can, otherwise on
 * the main thread. Both paths share one signature, progress callback and
 * cancellation.
 */

interface RunOptions {
  onProgress?: (p: Progress) => void;
  signal?: AbortSignal;
  assets?: Record<string, InputFile>;
}

let worker: Worker | null = null;
let nextId = 1;
const pending = new Map<number, { resolve: (r: ToolResult) => void; reject: (e: Error) => void; onProgress?: (p: Progress) => void }>();

function getWorker(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "tools-engine" });
  worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
    const msg = event.data;
    const job = pending.get(msg.id);
    if (!job) return;
    if (msg.type === "progress") job.onProgress?.({ value: msg.value, label: msg.label });
    else {
      pending.delete(msg.id);
      if (msg.type === "done") job.resolve(msg.result);
      else job.reject(deserializeError(msg.error));
    }
  };
  worker.onerror = (event) => {
    // A crashed worker (e.g. out of memory) fails every job it held.
    const error = new ToolError("damaged", `The tool stopped unexpectedly${event.message ? `: ${event.message}` : ""}. The file may be too large for this device.`);
    for (const job of pending.values()) job.reject(error);
    pending.clear();
    worker?.terminate();
    worker = null;
  };
  return worker;
}

/**
 * Starts loading what `tool` needs, so a later run doesn't wait for it. Safe
 * to call at any time; a failure here is retried, and reported, by the run.
 */
export function warmTool(tool: string) {
  if (tool in WORKER_TOOLS && typeof Worker !== "undefined") getWorker().postMessage({ type: "warm", tool } satisfies WorkerRequest);
  else if (MAIN_TOOLS[tool]) prepare(MAIN_TOOLS[tool], tool).catch(() => {});
}

/** Copies input bytes so the caller keeps its own (workers receive transferred copies). */
const copy = (f: InputFile): InputFile => ({ name: f.name, type: f.type, bytes: f.bytes.slice() });

export async function runTool(tool: string, files: InputFile[], options: ToolOptions, run: RunOptions = {}): Promise<ToolResult> {
  if (run.signal?.aborted) throw new ToolError("cancelled", "Cancelled.");
  const assets = run.assets ?? {};
  if (tool in WORKER_TOOLS && typeof Worker !== "undefined") {
    const w = getWorker();
    const id = nextId++;
    const inputs = files.map(copy);
    const assetCopies = Object.fromEntries(Object.entries(assets).map(([k, v]) => [k, copy(v)]));
    const transfer = [...inputs, ...Object.values(assetCopies)].map((f) => f.bytes.buffer as ArrayBuffer);
    return new Promise<ToolResult>((resolve, reject) => {
      pending.set(id, { resolve, reject, onProgress: run.onProgress });
      run.signal?.addEventListener("abort", () => w.postMessage({ type: "cancel", id } satisfies WorkerRequest), { once: true });
      w.postMessage({ type: "run", id, tool, files: inputs, options, assets: assetCopies } satisfies WorkerRequest, transfer);
    });
  }
  const load = MAIN_TOOLS[tool] ?? WORKER_TOOLS[tool];
  if (!load) throw new ToolError("unsupported", `Unknown tool “${tool}”.`);
  const fn = await prepare(load, tool);
  const controller = new AbortController();
  run.signal?.addEventListener("abort", () => controller.abort(), { once: true });
  try {
    return await fn(files, options, { signal: controller.signal, assets, progress: run.onProgress ?? (() => {}) });
  } catch (e) {
    if (controller.signal.aborted) throw new ToolError("cancelled", "Cancelled.");
    throw e;
  }
}
