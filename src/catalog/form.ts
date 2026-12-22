import type { Field, Tool } from "./types";

/* Form helpers, apart from the catalog so a tool page doesn't download every tool. */

/** Default option values for a tool, as the form starts. */
export function defaultOptions(tool: Pick<Tool, "fields">): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const f of tool.fields) {
    if ("default" in f && f.default !== undefined) out[f.key] = Array.isArray(f.default) ? [...f.default] : f.default;
    else if (f.type !== "asset") out[f.key] = "";
  }
  return out;
}

/** Whether a field is visible given the current option values. */
export function fieldVisible(field: Field, values: Record<string, unknown>): boolean {
  if (!field.when) return true;
  const v = values[field.when.key];
  if (field.when.equals !== undefined) return v === field.when.equals;
  if (field.when.notEquals !== undefined) return v !== field.when.notEquals;
  return true;
}
