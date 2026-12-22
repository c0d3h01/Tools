/** A file to work on. Paths work in Node, Bun and Deno only. */
export type FileInput = string | Uint8Array | ArrayBuffer | Blob | { name: string; type?: string; bytes: Uint8Array | ArrayBuffer };

export interface OutputFile {
  name: string;
  /** MIME type. */
  type: string;
  bytes: Uint8Array<ArrayBuffer>;
  /** Set on the ZIP that repeats the other files. */
  bundle?: true;
}

export interface ReportItem {
  label: string;
  value: string;
  tone?: "neutral" | "good" | "warn" | "bad";
}

export interface ToolResult {
  files: OutputFile[];
  /** Key facts, such as sizes and counts. */
  report?: ReportItem[];
  /** A summary to show, when a tool writes one. */
  text?: string;
  /** Details for programs, when a tool has any. */
  data?: unknown;
}

export interface Progress {
  /** 0 to 1, or undefined when it can't be known. */
  value?: number;
  label: string;
}

export interface RunSettings {
  signal?: AbortSignal;
  onProgress?: (progress: Progress) => void;
}

export type ToolErrorCode = "password_required" | "password_wrong" | "invalid_input" | "unsupported" | "not_pdf" | "damaged" | "empty" | "network" | "rate_limited" | "cancelled" | "too_large";

/** An error a person can act on. `message` says what to do next. */
export class ToolError extends Error {
  readonly code: ToolErrorCode;
  constructor(code: ToolErrorCode, message: string);
}

export interface ToolInfo {
  id: ToolId;
  name: string;
  group: string;
  /** What it does and when to use it. */
  use: string;
  /** What it can't do, and which tool to use then. */
  avoid?: string;
  /** Accepted files, as an `accept` attribute. */
  accept: string;
  minFiles: number;
  maxFiles: number;
  /** True when the `text` option can take the place of a file. */
  allowNoInput: boolean;
  outputs: string[];
  keywords: string[];
}

export type ToolId = keyof ToolOptions;

type Needed<T> = { [K in keyof T]-?: undefined extends T[K] ? never : K }[keyof T];
type Rest<K extends ToolId> = [Needed<ToolOptions[K]>] extends [never] ? [options?: ToolOptions[K], settings?: RunSettings] : [options: ToolOptions[K], settings?: RunSettings];

/** Runs a tool on this device. Nothing is uploaded. */
export function runTool<K extends ToolId>(tool: K, files: FileInput | readonly FileInput[], ...rest: Rest<K>): Promise<ToolResult>;

/** Every tool. */
export function listTools(): ToolInfo[];
/** One tool, or undefined when there is none with this id. */
export function getTool(id: string): ToolInfo | undefined;
/** The tools that fit a task described in plain words, best first. Empty when nothing does. */
export function findTools(task: string, limit?: number): ToolInfo[];
/** JSON Schema of a tool's options, for forms and for AI tool definitions. */
export function optionsSchema(tool: ToolInfo): Record<string, unknown>;
export const groups: readonly { id: string; name: string; label: string; blurb: string }[];
