/** A run of inline text: plain, **strong** or `code`. */
export interface Run {
  kind: "text" | "strong" | "code";
  text: string;
}

/**
 * Splits a line into runs for the light Markdown that result text uses.
 * Unmatched markers stay as literal text; nothing is ever parsed as HTML.
 */
export function inline(line: string): Run[] {
  const runs: Run[] = [];
  const re = /\*\*(.+?)\*\*|`([^`]+)`/g;
  let last = 0;
  for (let m = re.exec(line); m; m = re.exec(line)) {
    if (m.index > last) runs.push({ kind: "text", text: line.slice(last, m.index) });
    runs.push(m[1] !== undefined ? { kind: "strong", text: m[1] } : { kind: "code", text: m[2]! });
    last = m.index + m[0].length;
  }
  if (last < line.length) runs.push({ kind: "text", text: line.slice(last) });
  return runs;
}
