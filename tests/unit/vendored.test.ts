import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { vendorUrl } from "~/engine/vendored";

describe("vendored engine files", () => {
  it("are addressed by a hash of their folder's contents", () => {
    for (const path of ["pdfjs/pdf.worker.min.mjs", "qpdf/qpdf.wasm", "ocr/eng.traineddata.gz", "fonts/liberation/LiberationSans-Regular.ttf"]) {
      const url = vendorUrl(path);
      expect(url).toMatch(/^\/vendor\/[a-z]+\.[0-9a-f]{10}\//);
      expect(existsSync(new URL(`../../public${url}`, import.meta.url)), url).toBe(true);
    }
    expect(vendorUrl("pdfjs/")).toMatch(/^\/vendor\/pdfjs\.[0-9a-f]{10}\/$/);
  });

  it("are the only thing served under /vendor/, so the long cache is safe", () => {
    const folders = Object.values(JSON.parse(readFileSync(new URL("../../public/vendor/folders.json", import.meta.url), "utf8")) as Record<string, string>);
    expect(folders.length).toBeGreaterThan(0);
    expect(folders.every((f) => /\.[0-9a-f]{10}$/.test(f))).toBe(true);
  });
});
