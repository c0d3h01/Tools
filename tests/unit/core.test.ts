import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { CoreError, core } from "~/engine/core";

describe("Tools core", () => {
  it("is the build its manifest describes", () => {
    const dir = new URL("../../vendor/tools-core/", import.meta.url);
    const manifest = JSON.parse(readFileSync(new URL("manifest.json", dir), "utf8"));
    for (const entry of [manifest.wasm, manifest.pdf, manifest.ocr]) {
      const wasm = readFileSync(new URL(entry.file, dir));
      expect(wasm.length).toBe(entry.bytes);
      expect(createHash("sha256").update(wasm).digest("hex")).toBe(entry.sha256);
    }
    expect(core("version")).toBe(manifest.version);
  });

  it("reports failures with a stable kind", () => {
    expect(() => core("no.such.operation")).toThrow(CoreError);
    try {
      core("base64.decode", { text: "ab$c" });
    } catch (e) {
      expect((e as CoreError).kind).toBe("base64_character");
      expect((e as CoreError).details.position).toBe(3);
    }
  });
});
