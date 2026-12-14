export type GroupId = "organize" | "optimize" | "convert" | "edit" | "security" | "images" | "files" | "ai";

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

/**
 * Tools may only process user content on the device.
 */
export type Runtime = "device";

export interface Tool {
  id: string;
  name: string;
  short: string;
  group: GroupId;
  icon: string;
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
  popular?: boolean;
  /** A dedicated interactive panel replaces or augments the generic form. */
  special?: "metadata" | "fill-form" | "chat";
  tips?: string[];
  notes?: string;
  /** Short sentence describing how the browser does the work. */
  how: string;
}
