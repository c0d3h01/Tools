import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { locale, paths } from "../../src/catalog/locale";
import { TOOLS, defaultOptions } from "../../src/catalog/tools";
import { highlight } from "../../src/lib/search";
import { runLocal } from "../../src/engine/local";

describe("workspace catalog", () => {
  it("supports old URLs and explicit locales", () => {
    expect(paths().map(x=>x.params.lang)).toEqual([undefined,"en","es"]);
    expect(locale("/es/tools/merge/").route).toBe("/tools/merge/");
    expect(locale("/en/tools/merge/").es).toBe(false);
    expect(locale("/essay/").prefix).toBe("");
    expect(highlight("Páginas", "paginas")).toEqual([{text:"Páginas",match:true}]);
  });
  it("preserves engine parameters in every Spanish tool", () => {
    for (const tool of TOOLS) {
      const translated = locale("/es/").localize(tool);
      expect(translated.id).toEqual(tool.id);
      expect(defaultOptions(translated)).toEqual(defaultOptions(tool));
      expect(translated.name).not.toEqual(tool.name);
      expect(tool.runtime).toEqual("device");
    }
  });
  it("provides a discoverable guide for each tool", () => {
    const index = readFileSync("public/llms.txt","utf8");
    for(const {id,name} of TOOLS) {
      expect(index).toContain("/guides/"+id+".md");
      const guide = readFileSync("public/guides/"+id+".md","utf8");
      expect(guide).toContain("# "+name);
      expect(guide).toMatch(/## When to use it\n\n[^#\n]+/);
    }
  });
  it("rejects invalid automation calls before starting processing", async () => {
    await expect(runLocal("constructor",[])).rejects.toMatchObject({code:"invalid_input"});
    await expect(runLocal("merge",[])).rejects.toMatchObject({code:"invalid_input"});
  });
});
