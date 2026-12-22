/** A file handed to a tool. Bytes are owned by the tool for the call. */
export interface InputFile {
  name: string;
  type: string;
  bytes: Uint8Array;
}

export interface OutputFile {
  name: string;
  type: string;
  bytes: Uint8Array;
  /** Set on the ZIP that repeats the other files, for a one-click download. */
  bundle?: true;
}

export interface ReportItem {
  label: string;
  value: string;
  tone?: "neutral" | "good" | "warn" | "bad";
  /** Long values people paste elsewhere (checksums, Base64, HTML): shown in monospace with a Copy button. */
  copy?: boolean;
}

export interface ToolResult {
  files: OutputFile[];
  /** Key facts shown with the result (sizes, counts, warnings). */
  report?: ReportItem[];
  /** Text to show inline, e.g. a summary. Markdown-light: paragraphs and "- " bullets. */
  text?: string;
  /** Machine-readable detail, e.g. redaction matches. Downloaded as JSON when present. */
  data?: unknown;
}

export interface Progress {
  /** 0..1, or undefined when indeterminate. */
  value?: number;
  label: string;
}

export interface ToolContext {
  progress: (p: Progress) => void;
  signal: AbortSignal;
  /** Extra files attached through `asset` fields, by field key. */
  assets: Record<string, InputFile>;
}

export type ToolOptions = Record<string, unknown>;

export type ToolRun = (files: InputFile[], options: ToolOptions, ctx: ToolContext) => Promise<ToolResult>;
