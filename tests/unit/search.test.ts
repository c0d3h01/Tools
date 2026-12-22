import { describe, expect, it } from "vitest";
import { GROUP_MAP, TOOLS, toolHref } from "~/catalog/tools";
import { search, subsequence, type SearchTool } from "~/lib/search";

const tools: SearchTool[] = TOOLS.map((t) => ({
  href: toolHref(t.id),
  name: t.name,
  tagline: t.tagline,
  description: t.description,
  keywords: [t.short, GROUP_MAP[t.group].name, ...t.keywords].join(" ").toLowerCase(),
}));
const ids = (q: string) => search(tools, q).map((h) => h.tool.href.split("/")[2]);

describe("search", () => {
  it("puts a name prefix first", () => {
    expect(ids("merge")[0]).toBe("merge");
    expect(ids("compress")[0]).toBe("compress");
  });
  it("matches keywords, like combine for merge", () => {
    expect(ids("combine")).toContain("merge");
  });
  it("needs every word to match", () => {
    const r = ids("pdf word");
    expect(r).toContain("pdf-to-word");
    expect(r).toContain("word-to-pdf");
    expect(r).not.toContain("merge");
  });
  it("matches words, not the middle of words", () => {
    expect(ids("word")).not.toContain("protect");
  });
  it("forgives dropped letters in a name", () => {
    expect(subsequence("cmprs", "compresspdf")).toBe(true);
    expect(ids("cmprs")).toContain("compress");
  });
  it("lists every tool for an empty query, in catalogue order", () => {
    expect(ids(" ")).toEqual(TOOLS.map((t) => t.id));
  });
  it("returns nothing for nonsense", () => {
    expect(ids("zzqxv")).toEqual([]);
  });
});
