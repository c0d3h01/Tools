import { GROUPS, TOOLS } from "../../../src/catalog/tools";
import type { Field, Group, Tool } from "../../../src/catalog/types";
import { CHOOSING } from "./choosing";

/*
 * The site's catalog as this package offers it. Two things differ: nothing
 * may leave the device, so the options that send a page to a server are gone,
 * and an option whose default only suits a form has to be given instead.
 */

/** JSON Schema, as far as the tools need it. */
export interface JsonSchema {
  type?: string | string[];
  description?: string;
  properties?: Record<string, JsonSchema>;
  additionalProperties?: boolean | JsonSchema;
  required?: string[];
  items?: JsonSchema;
  enum?: (string | number)[];
  default?: unknown;
  minimum?: number;
  maximum?: number;
  minItems?: number;
  maxItems?: number;
  pattern?: string;
}

/** An option that isn't a form field, because the site sets it with an editor. */
export interface ExtraOption {
  key: string;
  schema: JsonSchema;
  /** Its TypeScript type. */
  type: string;
}

export interface PackageTool extends Pick<Tool, "id" | "name" | "group" | "accept" | "minFiles" | "maxFiles" | "allowNoInput" | "fields" | "keywords" | "outputs"> {
  /** What it does and when to use it. */
  use: string;
  /** What it can't do, and which tool to use then. */
  avoid?: string;
  /** Other words people use for the job, for search. */
  also?: string;
  extras: ExtraOption[];
}

const REMOVED: Record<string, string[]> = { "html-to-pdf": ["url", "fidelity"] };

const CHANGED: Record<string, Record<string, Partial<Field>>> = {
  split: { ranges: { default: undefined } },
  watermark: { text: { default: undefined } },
  "crop-image": { mode: { default: undefined, required: true } },
  redact: { terms: { help: "One per line. Each is matched on every page, ignoring case." } },
  "resize-image": { width: { default: 0, help: "0 keeps the proportions." } },
};

const number = (description: string, minimum?: number, maximum?: number): JsonSchema => ({ type: "number", description, minimum, maximum });

const EXTRAS: Record<string, ExtraOption[]> = {
  "fill-form": [
    {
      key: "values",
      type: "Record<string, string | boolean | string[]>",
      schema: {
        type: "object",
        description: "Field name to value: text, true or false for a checkbox, one of the choices for a radio group or dropdown, or a list of choices for a list. `export-form` gives the names.",
        additionalProperties: { type: ["string", "number", "boolean", "array"] },
      },
    },
  ],
  redact: [
    {
      key: "areas",
      type: "{ page: number; x: number; y: number; width: number; height: number }[]",
      schema: {
        type: "array",
        description: "Areas to black out. `page` counts from 1. The rest are fractions of the page (0 to 1), measured from its top-left corner as it is displayed.",
        items: {
          type: "object",
          properties: { page: { type: "integer", minimum: 1 }, x: number("From the left", 0, 1), y: number("From the top", 0, 1), width: number("Width", 0, 1), height: number("Height", 0, 1) },
          required: ["page", "x", "y", "width", "height"],
          additionalProperties: false,
        },
      },
    },
  ],
  "crop-image": [
    {
      key: "areas",
      type: "{ x: number; y: number; width: number; height: number }[]",
      schema: {
        type: "array",
        description: "For `area` mode: the part of each picture to keep, in pixels from its top-left corner. One for each file, in the same order.",
        items: {
          type: "object",
          properties: { x: number("From the left", 0), y: number("From the top", 0), width: number("Width", 1), height: number("Height", 1) },
          required: ["x", "y", "width", "height"],
          additionalProperties: false,
        },
      },
    },
  ],
};

function forPackage(tool: Tool): PackageTool {
  const removed = REMOVED[tool.id] ?? [];
  const changed = CHANGED[tool.id] ?? {};
  // The site's own descriptions are about its pages ("drag a frame"), so they are left out.
  const { id, name, group, accept, minFiles, maxFiles, allowNoInput, keywords, outputs } = tool;
  return {
    ...{ id, name, group, accept, minFiles, maxFiles, keywords, outputs },
    ...CHOOSING[id]!,
    allowNoInput: allowNoInput && id !== "html-to-pdf",
    // crop-image's shape only guides a frame being drawn; here the frame is given in pixels.
    fields: tool.fields.filter((f) => !removed.includes(f.key) && !(tool.id === "crop-image" && f.key === "shape")).map((f) => (changed[f.key] ? ({ ...f, ...changed[f.key] } as Field) : f)),
    extras: EXTRAS[tool.id] ?? [],
  };
}

const ALL: PackageTool[] = TOOLS.map(forPackage);
const BY_ID = new Map(ALL.map((t) => [t.id, t]));

export const groups: readonly Group[] = GROUPS;

/** Every tool, in catalog order. */
export function listTools(): PackageTool[] {
  return [...ALL];
}

/** One tool, or undefined when there is none with this id. */
export function getTool(id: string): PackageTool | undefined {
  return BY_ID.get(id);
}

const COMMON = new Set("a an and any as at be by can do each every file files for from get have i in into is it its make me my of off on one or our out so some that the them then this to up want we which with you your convert create need how please put all new".split(" "));
/** Formats by the names their tools use. */
const SAME: Record<string, string> = { docx: "word", doc: "word", xlsx: "excel", xls: "excel", spreadsheet: "excel", pptx: "powerpoint", ppt: "powerpoint", slides: "powerpoint", jpeg: "jpg", md: "markdown", txt: "text", photos: "photo", images: "image", pictures: "picture" };
const words = (s: string) =>
  s
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((w) => w.length > 1 && !COMMON.has(w))
    .map((w) => SAME[w] ?? w);

/** What to look a tool up by, with how much a match says. */
const INDEX = ALL.map((tool) => ({
  tool,
  parts: [
    { weight: 6, words: words(`${tool.id} ${tool.name}`) },
    { weight: 5, words: words(`${tool.keywords.join(" ")} ${tool.also ?? ""}`) },
    { weight: 2, words: words(`${tool.use} ${tool.outputs.join(" ")}`) },
  ],
}));

const matches = (a: string, b: string) => a === b || (a.length > 3 && b.startsWith(a)) || (b.length > 3 && a.startsWith(b));

/** The tools that fit a task described in plain words, best first. Empty when nothing does. */
export function findTools(task: string, limit = 5): PackageTool[] {
  const scores = new Map<PackageTool, number>();
  const add = (tool: PackageTool, n: number) => scores.set(tool, (scores.get(tool) ?? 0) + n);
  const asked = [...new Set(words(task))];
  let telling = false;
  for (const word of asked) {
    const hits = INDEX.map(({ tool, parts }) => ({ tool, weight: Math.max(0, ...parts.filter((p) => p.words.some((w) => matches(word, w))).map((p) => p.weight)) })).filter((h) => h.weight > 0);
    // A word that few tools share says more than one like "pdf", which alone says nothing.
    const rarity = Math.log(ALL.length / Math.max(1, hits.length));
    if (hits.length && rarity > 1) telling = true;
    for (const { tool, weight } of hits) add(tool, weight * rarity);
  }
  // "xlsx to pdf" is not "pdf to xlsx".
  const conversion = /([a-z0-9]+)\s+(?:in)?to\s+(?:an?\s+)?([a-z0-9]+)/i.exec(task);
  const [from, to] = conversion ? [conversion[1]!, conversion[2]!].map((w) => SAME[w.toLowerCase()] ?? w.toLowerCase()) : [];
  for (const tool of from ? ALL : []) {
    if (tool.id !== `${from}-to-${to}`) continue;
    add(tool, 20);
    telling = true;
  }
  if (!telling) return [];
  const ranked = [...scores].sort((a, b) => b[1] - a[1]);
  // Leave out the tail that only shares a common word.
  return ranked.filter(([, score]) => score > ranked[0]![1] / 4).slice(0, limit).map(([tool]) => tool);
}
