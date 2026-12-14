/*
 * Tool search: ranking and match highlighting for the search panel.
 * Pure functions so they can be unit-tested without a browser.
 */
import type { GroupId, Runtime } from "~/catalog/types";

export interface SearchTool {
  id: string;
  href: string;
  name: string;
  tagline: string;
  description: string;
  group: GroupId;
  groupName: string;
  icon: string;
  runtime: Runtime;
  /** Lower-case short name and keywords, space separated. */
  keywords: string;
  input: string;
  /** How many files it takes: 0 none, 1 one, more for a batch. */
  files: number;
  outputs: string[];
}

export interface SearchIndex {
  groups: { id: GroupId; name: string; label: string; count: number }[];
  popular: string[];
  tools: SearchTool[];
}

export interface Hit {
  tool: SearchTool;
  score: number;
}

const fold = (text: string) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
const words = (q: string) => fold(q).trim().split(/\s+/).filter(Boolean);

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
  const name = fold(tool.name);
  const nameWords = name.split(/[\s/-]+/);
  const tags = fold(`${tool.keywords} ${tool.groupName} ${tool.input}`).split(/[^\p{L}\p{N}]+/u);
  const body = fold(`${tool.tagline} ${tool.description}`).split(/[^\p{L}\p{N}]+/u);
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

/** Ranked matches, optionally limited to one group. Ties keep catalogue order. */
export function search(tools: SearchTool[], query: string, group?: GroupId | null): Hit[] {
  const out: Hit[] = [];
  for (const tool of tools) {
    if (group && tool.group !== group) continue;
    const score = scoreTool(tool, query);
    if (score !== null) out.push({ tool, score });
  }
  return out.sort((a, b) => a.score - b.score);
}

export interface Segment {
  text: string;
  match: boolean;
}

/** Split `text` into runs, marking the parts that match a query word. */
export function highlight(text: string, query: string): Segment[] {
  const q = words(query).sort((a, b) => b.length - a.length);
  if (!q.length) return [{ text, match: false }];
  const lower = fold(text);
  const marks = new Array<boolean>(text.length).fill(false);
  for (const w of q) {
    let at = lower.indexOf(w);
    while (at !== -1) {
      for (let i = at; i < at + w.length; i++) marks[i] = true;
      at = lower.indexOf(w, at + w.length);
    }
  }
  const out: Segment[] = [];
  for (let i = 0; i < text.length; i++) {
    const last = out[out.length - 1];
    if (last && last.match === marks[i]) last.text += text[i];
    else out.push({ text: text[i]!, match: marks[i]! });
  }
  return out;
}
