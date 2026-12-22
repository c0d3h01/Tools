import { fieldVisible } from "../../../src/catalog/form";
import type { Field } from "../../../src/catalog/types";
import { ToolError, invalid } from "../../../src/engine/errors";
import type { PackageTool } from "./catalog";

/*
 * Checks a caller's options against the catalog. The site's form can't send
 * a wrong option, but code can, and an option that is quietly ignored gives a
 * wrong file. So anything unknown, out of range or without effect is refused,
 * with a message that says what to send instead.
 */

const quote = (v: unknown) => (typeof v === "string" ? `“${v}”` : JSON.stringify(v));
const list = (values: readonly (string | number)[]) => values.map(String).join(", ");

function toNumber(value: unknown): number {
  return typeof value === "string" && value.trim() ? Number(value) : typeof value === "number" ? value : Number.NaN;
}

/** One option's value in the type its tool expects. Strings are accepted for numbers and switches, as a command line sends them. */
function readValue(field: Field, value: unknown): unknown {
  const bad = (expected: string) => invalid(`\`${field.key}\` must be ${expected}, not ${quote(value)}.`);
  switch (field.type) {
    case "toggle":
      if (typeof value === "boolean") return value;
      if (value === "true" || value === "false") return value === "true";
      throw bad("true or false");
    case "number":
    case "range": {
      const n = toNumber(value);
      if (!Number.isFinite(n) || n < field.min || n > field.max) throw bad(`a number from ${field.min} to ${field.max}`);
      return n;
    }
    case "select":
    case "segment":
    case "cards": {
      const option = field.options.find((o) => String(o.value) === String(value));
      if (!option) throw bad(`one of: ${list(field.options.map((o) => o.value))}`);
      return option.value;
    }
    case "checks": {
      const chosen = typeof value === "string" ? value.split(",").map((v) => v.trim()).filter(Boolean) : value;
      const allowed = field.options.map((o) => o.value);
      if (!Array.isArray(chosen) || !chosen.every((v) => allowed.includes(v as string))) throw bad(`a list with any of: ${list(allowed)}`);
      return chosen;
    }
    case "color":
      if (typeof value !== "string" || !/^#[0-9a-f]{6}$/i.test(value)) throw bad("a colour such as #1a2b3c");
      return value;
    case "pages":
      if (Array.isArray(value) && value.every((v) => Number.isInteger(v) && v > 0)) return value.join(", ");
      if (typeof value === "number" && Number.isInteger(value) && value > 0) return String(value);
      if (typeof value !== "string") throw bad("page numbers such as “1-3, 8”");
      return value;
    case "asset":
      return value;
    default:
      if (field.key === "terms" && Array.isArray(value) && value.every((v) => typeof v === "string")) return value.join("\n");
      if (typeof value === "string") return value;
      if (typeof value === "number") return String(value);
      throw bad("text");
  }
}

const describeWhen = (field: Field) => {
  const w = field.when!;
  return w.equals !== undefined ? `\`${w.key}\` is ${quote(w.equals)}` : `\`${w.key}\` isn't ${quote(w.notEquals)}`;
};

/** Defaults plus the given options, checked. Options for files (type "asset") are passed through. */
export function resolveOptions(tool: PackageTool, given: Record<string, unknown> = {}): Record<string, unknown> {
  const fields = new Map(tool.fields.map((f) => [f.key, f]));
  const extras = new Set(tool.extras.map((e) => e.key));
  const out: Record<string, unknown> = {};
  for (const f of tool.fields) if ("default" in f && f.default !== undefined) out[f.key] = Array.isArray(f.default) ? [...f.default] : f.default;

  const set = Object.entries(given).filter(([, v]) => v !== undefined && v !== null);
  for (const [key, value] of set) {
    const field = fields.get(key);
    if (field) out[key] = readValue(field, value);
    else if (extras.has(key)) out[key] = value;
    else {
      const known = [...fields.keys(), ...extras];
      throw invalid(known.length ? `\`${tool.id}\` has no option \`${key}\`. It has: ${known.join(", ")}.` : `\`${tool.id}\` has no options, so remove \`${key}\`.`);
    }
  }
  for (const [key] of set) {
    const field = fields.get(key);
    if (field && !fieldVisible(field, out)) throw invalid(`\`${key}\` only has an effect when ${describeWhen(field)}. Set that too, or remove \`${key}\`.`);
  }
  for (const f of tool.fields) {
    if (f.required && fieldVisible(f, out) && (out[f.key] === undefined || (typeof out[f.key] === "string" && !(out[f.key] as string).trim()))) {
      throw invalid(`\`${tool.id}\` needs \`${f.key}\`${f.when ? ` when ${describeWhen(f)}` : ""}.${"options" in f ? ` Use one of: ${list(f.options.map((o) => o.value))}.` : ""}`);
    }
  }
  return out;
}

export function checkFileCount(tool: PackageTool, count: number) {
  if (tool.maxFiles === 0 && count) throw invalid(`\`${tool.id}\` doesn't take files.`);
  if (count > tool.maxFiles) throw invalid(`\`${tool.id}\` takes ${tool.maxFiles === 1 ? "one file" : `at most ${tool.maxFiles} files`}, not ${count}.`);
  if (count < tool.minFiles && !tool.allowNoInput) throw invalid(`\`${tool.id}\` needs ${tool.minFiles === 1 ? "a file" : `at least ${tool.minFiles} files`}.`);
}

/** The options as the engine takes them, once the files are known. */
export function engineOptions(tool: PackageTool, options: Record<string, unknown>, fileCount: number): Record<string, unknown> {
  if (tool.id === "redact" && options.areas !== undefined) {
    if (!Array.isArray(options.areas)) throw invalid("`areas` must be a list.");
    // Callers count pages from 1, as everywhere else; the engine's editor counts from 0.
    const areas = (options.areas as { page?: unknown; x?: unknown; y?: unknown; width?: unknown; height?: unknown }[]).map((a, i) => {
      const inside = [a?.x, a?.y, a?.width, a?.height].every((n) => typeof n === "number" && n >= 0 && n <= 1) && (a.width as number) > 0 && (a.height as number) > 0;
      if (!inside || !Number.isInteger(a.page) || (a.page as number) < 1) throw invalid(`Area ${i + 1} is wrong. It needs a \`page\` from 1, and \`x\`, \`y\`, \`width\` and \`height\` as fractions of the page from 0 to 1.`);
      return { ...a, page: (a.page as number) - 1 };
    });
    return { ...options, areas };
  }
  if (tool.id === "crop-image") {
    const areas = options.areas;
    if (options.mode !== "area") {
      if (areas !== undefined) throw invalid("`areas` only has an effect when `mode` is “area”.");
      return options;
    }
    const ok = Array.isArray(areas) && areas.length === fileCount && areas.every((a) => a && [a.x, a.y, a.width, a.height].every((n) => typeof n === "number" && Number.isFinite(n) && n >= 0) && a.width > 0 && a.height > 0);
    if (!ok) throw invalid("`mode` “area” needs `areas`: one { x, y, width, height } in pixels for each file.");
  }
  if (tool.id === "fill-form") {
    const values = options.values;
    if (!values || typeof values !== "object" || Array.isArray(values) || !Object.keys(values).length) throw invalid("`fill-form` needs `values`, with a value for each field name. Run `export-form` to see the names.");
  }
  return options;
}

export { ToolError };
