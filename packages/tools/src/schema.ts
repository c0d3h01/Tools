import type { Field } from "../../../src/catalog/types";
import type { JsonSchema, PackageTool } from "./catalog";

const FORMATS: Partial<Record<string, string>> = {
  pages: "Page numbers from 1, such as “1-3, 8”.",
  color: "A colour such as #1a2b3c.",
  asset: "Path of a picture file.",
};

/** What an option means, in one line. */
export function describeField(f: Field): string {
  if (f.key === "password") return "Password that opens the PDF, if it is encrypted.";
  const parts = [`${f.label}.`];
  if (FORMATS[f.type]) parts.push(FORMATS[f.type]!);
  if ("suffix" in f && f.suffix) parts.push(`In ${f.suffix === "%" ? "percent" : f.suffix}.`);
  if (f.help) parts.push(/[.!?]$/.test(f.help) ? f.help : `${f.help}.`);
  if (f.when) parts.push(`${f.required ? "Needed" : "Only"} when \`${f.when.key}\` ${f.when.equals !== undefined ? `is \`${f.when.equals}\`` : `isn't \`${f.when.notEquals}\``}.`);
  return parts.join(" ");
}

function fieldSchema(f: Field): JsonSchema {
  const base: JsonSchema = { description: describeField(f), ...("default" in f && f.default !== undefined ? { default: f.default } : {}) };
  switch (f.type) {
    case "toggle":
      return { type: "boolean", ...base };
    case "number":
    case "range":
      return { type: "number", ...base, minimum: f.min, maximum: f.max };
    case "select":
    case "segment":
    case "cards": {
      const meaning = f.options.filter((o) => String(o.value).toLowerCase() !== o.label.toLowerCase()).map((o) => `${o.value} = ${o.label}${o.hint ? ` (${o.hint})` : ""}`);
      return { type: typeof f.options[0]?.value === "number" ? "number" : "string", ...base, description: `${base.description}${meaning.length ? ` ${meaning.join("; ")}.` : ""}`, enum: f.options.map((o) => o.value) };
    }
    case "checks":
      return { type: "array", ...base, items: { type: "string", enum: f.options.map((o) => o.value) } };
    case "color":
      return { type: "string", ...base, pattern: "^#[0-9a-fA-F]{6}$" };
    default:
      return { type: "string", ...base };
  }
}

/** JSON Schema (2020-12) of a tool's options. */
export function optionsSchema(tool: PackageTool): JsonSchema {
  const required = tool.fields.filter((f) => f.required && !f.when).map((f) => f.key);
  if (tool.id === "fill-form") required.push("values");
  return {
    type: "object",
    properties: { ...Object.fromEntries(tool.fields.map((f) => [f.key, fieldSchema(f)])), ...Object.fromEntries(tool.extras.map((e) => [e.key, e.schema])) },
    ...(required.length ? { required } : {}),
    additionalProperties: false,
  };
}

export const describeTool = (tool: PackageTool) => (tool.avoid ? `${tool.use} ${tool.avoid}` : tool.use);
