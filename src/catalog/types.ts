export type GroupId = "organize" | "optimize" | "convert" | "edit" | "security" | "images" | "files";

export interface Group {
  id: GroupId;
  name: string;
  label: string;
  blurb: string;
}

type FieldValue = string | number | boolean | string[];

export interface Option<V extends string | number = string | number> {
  value: V;
  label: string;
  hint?: string;
}

/** Show a field only when another field has (or does not have) a value. */
export interface When {
  key: string;
  equals?: FieldValue;
  notEquals?: FieldValue;
}

interface FieldBase {
  key: string;
  label: string;
  help?: string;
  required?: boolean;
  advanced?: boolean;
  width?: "half" | "full";
  when?: When;
}

export type Field =
  | (FieldBase & { type: "text" | "password" | "url" | "textarea" | "pages"; default?: string; placeholder?: string })
  | (FieldBase & { type: "number"; default: number; min: number; max: number; step?: number; suffix?: string })
  | (FieldBase & { type: "range"; default: number; min: number; max: number; step: number; format?: "percent" | "number" | "degrees" })
  | (FieldBase & { type: "toggle"; default: boolean })
  | (FieldBase & { type: "color"; default: string })
  | (FieldBase & { type: "select" | "segment" | "cards"; default: string | number; options: Option[] })
  | (FieldBase & { type: "checks"; default: string[]; options: Option<string>[] })
  | (FieldBase & { type: "asset"; accept: string });

/** Editors that work on a picture of the file. */
export type EditorKind = "crop-image" | "turn-image" | "crop-page" | "redact" | "pick-pages";

/**
 * Where a tool's work happens.
 *  - device: entirely in the browser; the file never leaves the device.
 *  - cloud:  a web page is rendered by Cloudflare Browser Run.
 */
export type Runtime = "device" | "cloud";

export interface Tool {
  id: string;
  name: string;
  short: string;
  group: GroupId;
  tagline: string;
  description: string;
  accept: string;
  multiple: boolean;
  minFiles: number;
  maxFiles: number;
  allowNoInput: boolean;
  fields: Field[];
  keywords: string[];
  outputs: string[];
  runtime: Runtime;
  /** What the page adds once a file is chosen: values read from it, or an editor (src/components/editors). */
  special?: "metadata" | "fill-form" | EditorKind;
  tips?: string[];
  notes?: string;
  /** Short sentence describing how the browser does the work. */
  how: string;
}

/** The parts of a tool its page needs in the browser. */
export type RunnerTool = Pick<Tool, "id" | "name" | "accept" | "multiple" | "minFiles" | "maxFiles" | "allowNoInput" | "fields" | "runtime" | "special">;

/** A tool offered as the next step for a finished PDF. */
export type NextTool = Pick<Tool, "id" | "name" | "maxFiles">;
