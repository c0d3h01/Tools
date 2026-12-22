import { existsSync, readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { TOOLS } from "~/catalog/tools";
import { findTools, getTool, listTools } from "../../packages/tools/src/catalog";
import { CHOOSING } from "../../packages/tools/src/choosing";
import { docs } from "../../packages/tools/src/generate";
import { EXAMPLES } from "../../packages/tools/src/guides";
import { checkFileCount, engineOptions, resolveOptions } from "../../packages/tools/src/options";
import { optionsSchema } from "../../packages/tools/src/schema";

const folder = new URL("../../packages/tools/", import.meta.url);
const read = (path: string) => readFileSync(new URL(path, folder), "utf8");
const ids = TOOLS.map((t) => t.id);

describe("the npm package", () => {
  it("has guides that match the catalog (run `npm run sdk:build` if not)", () => {
    const written = docs();
    for (const [file, text] of Object.entries(written)) expect(read(`docs/${file}`), file).toBe(text);
    expect(readdirSync(new URL("docs/tools/", folder)).sort()).toEqual(ids.map((id) => `${id}.md`).sort());
  });

  it("says when to use every tool, and points only to tools that exist", () => {
    expect(Object.keys(CHOOSING).sort()).toEqual([...ids].sort());
    const known = new Set([...ids, ...listTools().flatMap((t) => [...t.fields.map((f) => f.key), ...t.extras.map((e) => e.key), ...t.fields.flatMap((f) => ("options" in f ? f.options.map((o) => String(o.value)) : []))])]);
    for (const [id, { use, avoid = "" }] of Object.entries(CHOOSING)) for (const [, name] of `${use} ${avoid}`.matchAll(/`([a-zA-Z-]+)`/g)) expect(known, `${id} mentions ${name}`).toContain(name);
  });

  it("offers nothing that needs a server", () => {
    const html = getTool("html-to-pdf")!;
    expect(html.fields.map((f) => f.key)).not.toContain("url");
    expect(html.fields.map((f) => f.key)).not.toContain("fidelity");
    // A new tool or option that sends data has to be left out in catalog.ts too.
    expect(TOOLS.filter((t) => t.runtime === "cloud").map((t) => t.id)).toEqual(["html-to-pdf"]);
  });

  it("has examples that would run", () => {
    for (const tool of listTools()) {
      const example = EXAMPLES[tool.id];
      const options = resolveOptions(tool, example?.options);
      const files = example?.files?.length ?? tool.minFiles;
      checkFileCount(tool, files);
      engineOptions(tool, options, files);
      const known = Object.keys(optionsSchema(tool).properties!);
      for (const key of Object.keys(example?.options ?? {})) expect(known).toContain(key);
    }
  });

  it("uses the same library versions as the site", () => {
    const site = JSON.parse(read("../../package.json"));
    for (const [name, version] of Object.entries(JSON.parse(read("package.json")).dependencies)) expect({ ...site.devDependencies, ...site.dependencies }[name], name).toBe(version);
  });

  it("links only to files that exist", () => {
    for (const file of ["README.md", "AGENTS.md", "docs/integrating.md", "docs/choosing.md"]) {
      for (const [, link] of read(file).matchAll(/\]\((?!https?:|#)([^)#]+)/g)) expect(existsSync(new URL(link!, new URL(file, folder))), `${file} → ${link}`).toBe(true);
    }
  });
});

describe("finding a tool", () => {
  it.each([
    ["make my pdf smaller", "compress"],
    ["reorder pages", "extract-pages"],
    ["read text from a scanned document", "ocr"],
    ["text from image", "ocr"],
    ["remove gps location from photo", "clean-image"],
    ["combine files into one pdf", "merge"],
    ["hide social security numbers", "redact"],
    ["open a locked pdf", "unlock"],
    ["xlsx to pdf", "excel-to-pdf"],
    ["pdf to xlsx", "pdf-to-excel"],
    ["put my logo on every page", "watermark"],
    ["shrink photo to 200kb", "compress-image"],
  ])("%s", (task, id) => expect(findTools(task)[0]?.id).toBe(id));

  it("finds nothing for a job no tool does", () => {
    expect(findTools("sign a pdf")).toEqual([]);
    expect(findTools("")).toEqual([]);
  });
});
