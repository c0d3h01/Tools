import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Resolves the token sheet for each theme and checks the contrast promises
// documented at the top of src/styles/tokens.css.

const css = readFileSync(new URL("../../src/styles/tokens.css", import.meta.url), "utf8");

function block(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  const body = css.slice(start, css.indexOf("\n}", start));
  const vars: Record<string, string> = {};
  for (const m of body.matchAll(/(--[\w-]+):\s*([^;]+);/g)) vars[m[1]!] = m[2]!.trim();
  return vars;
}

const light = block(":root");
const dark = { ...light, ...block(':root[data-theme="dark"]') };

function resolve(theme: Record<string, string>, name: string, depth = 0): string {
  const value = theme[name];
  if (!value) throw new Error(`missing ${name}`);
  const ref = /^var\((--[\w-]+)\)$/.exec(value);
  if (ref) return resolve(theme, ref[1]!, depth + 1);
  return value;
}

function luminance(hex: string): number {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255).map((v) =>
    v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

const TEXT = ["--studio-accent", "--color-text", "--color-text-soft", "--color-text-muted", "--color-text-subtle", "--color-accent-text", "--color-brass-text", "--color-link", "--color-danger", "--color-success", "--color-warning", "--color-pen"];
const SURFACES = ["--color-page", "--color-surface", "--color-sunken"];
const GROUP_TEXT = ["organize", "optimize", "convert", "edit", "security", "images", "files", "ai"].map((g) => `--group-${g}-text`);

describe.each([
  ["light", light],
  ["dark", dark],
] as const)("%s theme", (_name, theme) => {
  it.each(TEXT.flatMap((t) => SURFACES.map((s) => [t, s] as const)))("%s on %s is at least 4.5:1", (text, surface) => {
    expect(contrast(resolve(theme, text), resolve(theme, surface))).toBeGreaterThanOrEqual(4.5);
  });

  it.each(GROUP_TEXT)("%s on the page is at least 4.5:1", (text) => {
    expect(contrast(resolve(theme, text), resolve(theme, "--color-page"))).toBeGreaterThanOrEqual(4.5);
  });

  it("accent buttons keep 4.5:1 label contrast", () => {
    expect(contrast(resolve(theme, "--color-on-accent"), resolve(theme, "--color-accent"))).toBeGreaterThanOrEqual(4.5);
  });

  it.each([
    ["--color-on-brass", "--color-brass"],
    ["--color-on-chrome", "--color-chrome"],
    ["--color-on-chrome-muted", "--color-chrome"],
    ["--color-on-inverse", "--color-inverse"],
    ["--color-on-danger", "--color-danger"],
    ["--color-on-band", "--color-band"],
  ])("%s on %s is at least 4.5:1", (fg, bg) => {
    expect(contrast(resolve(theme, fg), resolve(theme, bg))).toBeGreaterThanOrEqual(4.5);
  });

  it("control borders and focus rings reach 3:1", () => {
    for (const s of SURFACES) {
      expect(contrast(resolve(theme, "--color-border"), resolve(theme, s))).toBeGreaterThanOrEqual(3);
      expect(contrast(resolve(theme, "--color-focus"), resolve(theme, s))).toBeGreaterThanOrEqual(3);
    }
  });
});
