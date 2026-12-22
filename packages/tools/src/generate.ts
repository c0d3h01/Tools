import { listTools } from "./catalog";
import { chooseGuide, toolGuide } from "./guides";
import type { Field } from "../../../src/catalog/types";

/* What the build writes from the catalog: the Markdown in docs/ and the types of every tool's options. */

export function docs(): Record<string, string> {
  return { "choosing.md": chooseGuide(), ...Object.fromEntries(listTools().map((t) => [`tools/${t.id}.md`, toolGuide(t)])) };
}

function typeOf(f: Field): string {
  switch (f.type) {
    case "toggle":
      return "boolean";
    case "number":
    case "range":
      return "number";
    case "select":
    case "segment":
    case "cards":
      return f.options.map((o) => JSON.stringify(o.value)).join(" | ");
    case "checks":
      return `(${f.options.map((o) => JSON.stringify(o.value)).join(" | ")})[]`;
    case "pages":
      return "string | number[]";
    case "asset":
      return "FileInput";
    default:
      return f.key === "terms" ? "string | string[]" : "string";
  }
}

export function optionTypes(): string {
  const tools = listTools().map((t) => {
    const needed = (f: Field) => f.required && !f.when;
    const lines = [...t.fields.map((f) => `    ${f.key}${needed(f) ? "" : "?"}: ${typeOf(f)};`), ...t.extras.map((e) => `    ${e.key}${t.id === "fill-form" ? "" : "?"}: ${e.type};`)];
    return `  /** ${t.use} */\n  ${JSON.stringify(t.id)}: {${lines.length ? `\n${lines.join("\n")}\n  ` : ""}};`;
  });
  return `/** Every tool's options, by tool id. */\nexport interface ToolOptions {\n${tools.join("\n")}\n}\n`;
}
