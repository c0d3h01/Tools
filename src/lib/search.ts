/* Tool search: ranking for the search dialog. Pure, so it can be tested without a browser. */

export interface SearchTool {
  href: string;
  name: string;
  tagline: string;
  description: string;
  /** Lower-case short name, group and keywords, space separated. */
  keywords: string;
}

export interface Hit {
  tool: SearchTool;
  score: number;
}

const words = (q: string) => q.toLowerCase().trim().split(/\s+/).filter(Boolean);

/** True when every letter of `needle` appears in order in `hay` (for typos like "cmprs"). */
export function subsequence(needle: string, hay: string): boolean {
  let i = 0;
  for (const ch of hay) if (ch === needle[i] && ++i === needle.length) return true;
  return needle.length === 0;
}

/**
 * Score one tool against a query. Lower is better; null means no match.
 * Every query word must match somewhere. Name matches beat keyword
 * matches, which beat description matches (all by word prefix); a loose in-order letter match
 * on the name is the last resort.
 */
function scoreTool(tool: SearchTool, query: string): number | null {
  const q = words(query);
  if (!q.length) return 0;
  const name = tool.name.toLowerCase();
  const nameWords = name.split(/[\s/-]+/);
  const tags = tool.keywords.split(/[^a-z0-9]+/);
  const body = `${tool.tagline} ${tool.description}`.toLowerCase().split(/[^a-z0-9]+/);
  let total = 0;
  for (const w of q) {
    let s: number;
    if (name.startsWith(w)) s = 0;
    else if (nameWords.some((n) => n.startsWith(w))) s = 1;
    else if (name.includes(w)) s = 2;
    // Whole-word prefixes only, so "word" doesn't find "password".
    else if (tags.some((t) => t.startsWith(w))) s = 3;
    else if (w.length >= 3 && body.some((t) => t.startsWith(w))) s = 6;
    else if (w.length >= 3 && subsequence(w, name.replace(/\s+/g, ""))) s = 8;
    else return null;
    total += s;
  }
  return total / q.length;
}

/** Ranked matches. Ties keep catalogue order, and an empty query returns every tool. */
export function search(tools: SearchTool[], query: string): Hit[] {
  const out: Hit[] = [];
  for (const tool of tools) {
    const score = scoreTool(tool, query);
    if (score !== null) out.push({ tool, score });
  }
  return out.sort((a, b) => a.score - b.score);
}
