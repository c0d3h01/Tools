import useCases from "./use-cases.json" with { type: "json" };
import { mkdir, writeFile } from "node:fs/promises";
import { TOOLS } from "../src/catalog/tools.ts";

const root = new URL("../public/", import.meta.url);
const origin = process.env.PUBLIC_SITE_URL || "https://tools.harshalsawant.com";
const index = ["# Tools", "", "> Local browser utilities for PDFs, images and data. Never send document bytes to a hosted endpoint.", "", "## Tool guides", ""];
await mkdir(new URL("guides/",root), {recursive:true});
for (const tool of TOOLS) {
  const {id,name,description,tagline,accept,fields,outputs,how,notes,keywords} = tool;
  const options = fields.map(f => {
    const choices = f.options?.map(o => JSON.stringify(o.value)).join(", ");
    return `- \`${f.key}\` — ${f.label} (${f.type}${f.required ? ", required" : ""}). ${choices ? "Choices: "+choices+". " : ""}${f.help ?? ""}`.trim();
  });
  if(id==="ask-pdf") options.push("- `question` — Search terms or question (required).");
  if(id==="fill-form") options.push("- `values` — Object mapping PDF form field names to values.");
  const body = [
    `# ${name}`, description, "## When to use it", useCases[id],
    ...(tool.tips ?? []), ...(notes ? [notes] : []),
    "## Inputs", !tool.maxFiles ? "Text input only." : `${tool.allowNoInput ? "Optional files" : "Files"}: ${accept || "any format"}. Count: ${tool.allowNoInput?0:tool.minFiles}–${tool.maxFiles}.`,
    options.join("\n"), "## Outputs", outputs.map(o=>"- "+o).join("\n"),
    "## Local execution", how,
    `Open [${name}](${origin}/en/tools/${id}/) or call the local MCP tool \`${id}\`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](${origin}/integrations.md).`,
    `Search terms: ${keywords.join(", ")}.`
  ].filter(Boolean).join("\n\n");
  await writeFile(new URL(`guides/${id}.md`,root), body+"\n");
  index.push(`- [${name}](${origin}/guides/${id}.md): ${tagline}`);
}
await writeFile(new URL("llms.txt",root),index.join("\n")+"\n");
