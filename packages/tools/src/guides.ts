import type { Field } from "../../../src/catalog/types";
import { groups, listTools, type PackageTool } from "./catalog";
import { describeField } from "./schema";

/* Markdown guides, written from the catalog: the files in docs/, `tools help`, the MCP server and the site's copies. */

const cell = (s: string) => s.replaceAll("|", "\\|").replace(/\s+/g, " ").trim();
const code = (v: unknown) => `\`${v}\``;

function valuesOf(f: Field): string {
  switch (f.type) {
    case "toggle":
      return "`true` or `false`";
    case "number":
    case "range":
      return `${f.min} to ${f.max}`;
    case "select":
    case "segment":
    case "cards":
    case "checks":
      return `${f.type === "checks" ? "any of " : ""}${f.options.map((o) => (String(o.value).toLowerCase() === o.label.toLowerCase() ? code(o.value) : `${code(o.value)} ${o.label}${o.hint ? ` (${o.hint})` : ""}`)).join(", ")}`;
    case "color":
      return "`#rrggbb`";
    case "pages":
      return "`1-3, 8`";
    case "asset":
      return "a picture file";
    default:
      return "text";
  }
}

function defaultOf(f: Field): string {
  if (f.required && !f.when) return "**required**";
  if (!("default" in f) || f.default === undefined || f.default === "") return f.type === "pages" ? "all pages" : "none";
  return Array.isArray(f.default) ? (f.default.length ? f.default.map(code).join(", ") : "none") : code(f.default);
}

/** Options that show each tool at work, for its examples. Kept valid by a unit test. */
export const EXAMPLES: Record<string, { files?: string[]; options?: Record<string, unknown> }> = {
  merge: { files: ["cover.pdf", "report.pdf"] },
  split: { options: { ranges: "1-3, 4-10" } },
  "remove-pages": { options: { pages: "2, 5-7" } },
  "extract-pages": { options: { pages: "5, 1-3" } },
  rotate: { options: { angle: 90, pages: "2" } },
  crop: { options: { top: 10, bottom: 10, left: 5, right: 5 } },
  "n-up": { options: { perSheet: 4 } },
  compress: { options: { level: "high" } },
  ocr: { options: { language: "eng", alsoText: true } },
  pdfa: { options: { conformance: "2B" } },
  flatten: { options: { mode: "forms" } },
  "jpg-to-pdf": { files: ["page-1.jpg", "page-2.png"], options: { pageSize: "a4" } },
  "scan-to-pdf": { files: ["receipt.jpg"] },
  "excel-to-pdf": { files: ["figures.xlsx"] },
  "html-to-pdf": { files: ["invoice.html"], options: { paper: "a4" } },
  "pdf-to-jpg": { options: { format: "png", dpi: 150, pages: "1" } },
  "pdf-to-excel": { options: { format: "csv" } },
  "page-numbers": { options: { format: "page-n-of-total", skipFirst: true } },
  watermark: { options: { text: "DRAFT", opacity: 0.2 } },
  metadata: { options: { title: "Annual report" } },
  protect: { options: { userPassword: "a long password" } },
  unlock: { options: { password: "its password" } },
  redact: { options: { terms: "Ada Lovelace", patterns: ["email", "phone"] } },
  compare: { files: ["old.pdf", "new.pdf"] },
  "fill-form": { files: ["form.pdf"], options: { values: { name: "Ada Lovelace", agree: true } } },
  "export-form": { files: ["form.pdf"] },
  "compress-image": { options: { targetKB: 200 } },
  "resize-image": { options: { mode: "pixels", width: 1200 } },
  "convert-image": { files: ["photo.png"], options: { to: "webp" } },
  "crop-image": { options: { mode: "ratio", ratio: "16:9" } },
  "rotate-image": { options: { angle: 90 } },
  "make-favicon": { files: ["logo.png"] },
  "hash-file": { files: ["download.iso"] },
  "zip-files": { files: ["report.pdf", "photo.jpg"], options: { name: "for-ada" } },
  base64: { files: ["logo.png"], options: { dataUri: true } },
  "format-json": { options: { sortKeys: true } },
  "json-to-csv": { files: ["records.json"] },
  "qr-code": { files: [], options: { text: "https://example.com" } },
};

function exampleFiles(tool: PackageTool): string[] {
  if (EXAMPLES[tool.id]?.files) return EXAMPLES[tool.id]!.files!;
  const extension = /\.[a-z0-9]+/i.exec(tool.accept.split(",")[0] ?? "")?.[0] ?? ".pdf";
  return [{ ".pdf": "report.pdf", ".jpg": "photo.jpg", ".docx": "letter.docx", ".pptx": "talk.pptx", ".zip": "archive.zip", ".json": "data.json", ".csv": "data.csv" }[extension] ?? `input${extension}`];
}

const quoteArg = (s: string) => (/^[\w./:-]+$/.test(s) ? s : `'${s}'`);

/** A command that runs the tool. */
export function commandLine(tool: PackageTool): string {
  const args = Object.entries(EXAMPLES[tool.id]?.options ?? {}).map(([k, v]) => {
    const flag = `--${k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`;
    if (v === true) return flag;
    return `${flag} ${quoteArg(Array.isArray(v) ? v.join(",") : typeof v === "object" ? JSON.stringify(v) : String(v))}`;
  });
  return ["npx @c0d3h01/tools", tool.id, ...exampleFiles(tool).map(quoteArg), ...args].join(" ");
}

/** The same example as a call to the library. */
export function javascript(tool: PackageTool): string {
  const files = exampleFiles(tool);
  const list = files.length === 1 ? JSON.stringify(files[0]) : `[${files.map((f) => JSON.stringify(f)).join(", ")}]`;
  const options = EXAMPLES[tool.id]?.options;
  const literal = options ? JSON.stringify(options).replace(/"([A-Za-z]\w*)":/g, " $1: ").replace(/,(?=["{[])/g, ", ").replace(/}/g, " }") : "";
  return `const result = await runTool("${tool.id}", ${list}${literal ? `, ${literal}` : ""});`;
}

function filesOf(tool: PackageTool): string {
  if (tool.maxFiles === 0) return "None.";
  const count = tool.maxFiles === 1 ? "One file" : `${tool.minFiles} to ${tool.maxFiles} files`;
  const kinds = tool.accept.split(",").filter((a) => a.startsWith(".")).join(", ");
  const instead = tool.allowNoInput ? ", or the `text` option instead" : "";
  return `${count}${kinds ? `: ${kinds}` : " of any kind"}${instead}.`;
}

/** The guide for one tool. */
export function toolGuide(tool: PackageTool): string {
  const rows = [
    ...tool.fields.map((f) => `| ${code(f.key)} | ${cell(valuesOf(f))} | ${cell(defaultOf(f))} | ${cell(describeField(f))} |`),
    ...tool.extras.map((e) => `| ${code(e.key)} | ${cell(code(e.type))} | ${tool.id === "fill-form" ? "**required**" : "none"} | ${cell(e.schema.description ?? "")} |`),
  ];
  return `# ${tool.name} (\`${tool.id}\`)

${tool.use}
${tool.avoid ? `\n**Limits:** ${tool.avoid}\n` : ""}
**Input:** ${filesOf(tool)}
**Output:** ${tool.outputs.join("; ")}.

## Options

${rows.length ? `| Option | Values | Default | What it does |\n| --- | --- | --- | --- |\n${rows.join("\n")}` : "None."}

## Example

\`\`\`js
${javascript(tool)}
\`\`\`

\`\`\`sh
${commandLine(tool)}
\`\`\`
`;
}

/** Common jobs that need more than one tool, or that are easy to get wrong. */
const RECIPES: [string, string][] = [
  ["Read a PDF with a language model", "`pdf-to-markdown`. If it reports no text, the PDF is a scan: run `ocr`, then `pdf-to-markdown` on the result."],
  ["Turn photos of paper into a searchable PDF", "`scan-to-pdf`, then `ocr`."],
  ["Read the text in a picture", "`jpg-to-pdf`, then `ocr` with `alsoText`."],
  ["Fill in a form", "`export-form` for the field names, then `fill-form`, with `flatten` if nobody should edit it afterwards."],
  ["Share a document without private details", "`redact`, look at the result, then `metadata` with `strip`."],
  ["Get a PDF under a size limit", "`compress` with `balanced`, then `high`, then `extreme` on the original until it fits."],
  ["Get a picture under a size limit", "`compress-image` with `targetKB`."],
  ["Reorder pages", "`extract-pages` with the pages in the new order."],
  ["Work on a locked PDF", "Pass `password` to any PDF tool. The result isn't encrypted: use `protect` to lock it again."],
];

/** The guide to choosing a tool. `link` gives the address of a tool's own guide. */
export function chooseGuide(link: (id: string) => string = (id) => `tools/${id}.md`): string {
  const tools = listTools();
  return `# Choosing a tool

${tools.length} tools for PDFs, pictures and files. All of them run on the machine or in the browser that calls them, and none sends a file anywhere. Inputs are never changed: every result is a new file.

Find the job below, open that tool's guide for its options, then run it. Don't guess an option: an unknown one is refused, and the message lists the ones that exist.

## Common jobs

| Job | How |
| --- | --- |
${RECIPES.map(([job, how]) => `| ${cell(job)} | ${cell(how)} |`).join("\n")}

${groups
  .map(
    (g) => `## ${g.name}

| Tool | Use it to | Limits |
| --- | --- | --- |
${tools
  .filter((t) => t.group === g.id)
  .map((t) => `| [\`${t.id}\`](${link(t.id)}) | ${cell(t.use)} | ${cell(t.avoid ?? "")} |`)
  .join("\n")}`,
  )
  .join("\n\n")}

## When a tool fails

Errors carry a \`code\` and a sentence that says what to do next.

| Code | What to do |
| --- | --- |
| \`password_required\`, \`password_wrong\` | Ask for the password and pass it as \`password\`. |
| \`invalid_input\` | Fix the option or file that the message names. |
| \`not_pdf\`, \`damaged\` | Try \`repair\`, or get the file again. |
| \`empty\` | The file has nothing to work on, such as no text or no form. |
| \`unsupported\` | The format isn't supported, or an optional package is missing. The message says which. |
| \`too_large\` | Use fewer pages, a lower resolution or a smaller file. |
| \`cancelled\` | The caller stopped it. |
`;
}
