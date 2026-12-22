import { invalid } from "../errors";

/**
 * Parses "1-3, 5, 8-" style page lists into zero-based indices, in the order
 * written. Supports open ranges ("8-" to the end, "-3" from the start),
 * "last"/"end", reverse ranges ("5-3"), and "odd"/"even".
 */
export function parsePageList(input: unknown, pageCount: number, { allowEmpty = true, unique = false } = {}): number[] {
  const text = String(input ?? "").trim().toLowerCase();
  if (!text || text === "all") {
    if (!allowEmpty) throw invalid("Enter the pages to use, for example 1-3, 5.");
    return range(0, pageCount - 1);
  }
  const out: number[] = [];
  // Commas and semicolons separate parts; "1 3 5" (spaces only) also works.
  const parts = text.split(/[,;]+/).flatMap((p) => (p.includes("-") ? [p] : p.trim().split(/\s+/)));
  for (const raw of parts) {
    const part = raw.trim();
    if (!part) continue;
    if (part === "odd" || part === "even") {
      for (let i = part === "odd" ? 0 : 1; i < pageCount; i += 2) out.push(i);
      continue;
    }
    const m = /^(\d+|last|end)?\s*(-)?\s*(\d+|last|end)?$/.exec(part);
    if (!m || (!m[1] && !m[3])) throw invalid(`“${part}” is not a page or range. Use numbers like 2 or 4-7.`);
    const num = (v: string | undefined, fallback: number) => (v === undefined ? fallback : v === "last" || v === "end" ? pageCount : Number(v));
    const start = num(m[1], 1);
    const end = m[2] ? num(m[3], pageCount) : start;
    for (const n of [start, end]) {
      if (n < 1 || n > pageCount) throw invalid(`Page ${n} does not exist. This document has ${pageCount} page${pageCount === 1 ? "" : "s"}.`);
    }
    out.push(...range(start - 1, end - 1));
  }
  if (!out.length && !allowEmpty) throw invalid("Enter at least one page.");
  return unique ? [...new Set(out)] : out;
}

/** Parses a page list into groups, one per comma-separated part (for split). */
export function parseRangeGroups(input: unknown, pageCount: number): number[][] {
  const text = String(input ?? "").trim();
  if (!text) throw invalid("Enter at least one range, for example 1-3, 4-6.");
  return text
    .split(/[,;]/)
    .map((p) => p.trim())
    .filter(Boolean)
    .map((p) => parsePageList(p, pageCount, { allowEmpty: false }));
}

export function range(from: number, to: number): number[] {
  const out: number[] = [];
  if (from <= to) for (let i = from; i <= to; i++) out.push(i);
  else for (let i = from; i >= to; i--) out.push(i);
  return out;
}

/** "1-3, 5" style label for a sorted list of zero-based indices. */
export function describePages(indices: number[]): string {
  const sorted = [...new Set(indices)].sort((a, b) => a - b);
  const parts: string[] = [];
  for (let i = 0; i < sorted.length; ) {
    let j = i;
    while (j + 1 < sorted.length && sorted[j + 1] === sorted[j]! + 1) j++;
    parts.push(i === j ? `${sorted[i]! + 1}` : `${sorted[i]! + 1}-${sorted[j]! + 1}`);
    i = j + 1;
  }
  return parts.join(", ");
}

/** Writes zero-based indices as a page list in their own order, so "5, 1-3" comes back as "5, 1-3". */
export function writePageList(indices: number[]): string {
  const parts: string[] = [];
  for (let i = 0; i < indices.length; ) {
    let j = i;
    while (j + 1 < indices.length && indices[j + 1] === indices[j]! + 1) j++;
    parts.push(i === j ? `${indices[i]! + 1}` : `${indices[i]! + 1}-${indices[j]! + 1}`);
    i = j + 1;
  }
  return parts.join(", ");
}
