import { describe, expect, it } from "vitest";
import { exportForm, fillForm, inspectForm, inspectMetadata, metadata, protect, unlock } from "~/engine/tools/document";
import { rotate } from "~/engine/tools/organize";
import { pageLabel, pageNumbers, roman, watermark } from "~/engine/tools/stamp";
import { asInput, ctx, fixture, load, pageTexts, pdfOf } from "./helpers";

const sample = () => fixture("sample.pdf");
const PNG = fixture("sample-image.png", "image/png");

describe("stamps", () => {
  it("formats labels", () => {
    expect(roman(14)).toBe("xiv");
    expect(pageLabel("page-n-of-total", 2, 9)).toBe("Page 2 of 9");
  });

  it("numbers pages as real text, skipping the cover", async () => {
    const r = await pageNumbers([sample()], { format: "page-n-of-total", start: 1, position: "bc", fontSize: 10, skipFirst: true }, ctx());
    const texts = await pageTexts(pdfOf(r).bytes);
    expect(texts[0]).not.toMatch(/Page 1 of/);
    expect(texts[1]).toMatch(/Page 1 of 3/);
    expect(texts[3]).toMatch(/Page 3 of 3/);
  });

  it("numbers rotated pages upright", async () => {
    const rotated = await rotate([sample()], { angle: 90 }, ctx());
    const r = await pageNumbers([asInput(pdfOf(rotated))], { format: "n" }, ctx());
    expect((await pageTexts(pdfOf(r).bytes))[0]).toMatch(/\b1\b/);
  });

  it("watermarks with text, including non-Latin scripts, and with an image", async () => {
    const text = await watermark([sample()], { kind: "text", text: "DRAFT मसुदा", fontSize: 40, opacity: 0.3, rotation: 30 }, ctx());
    expect((await pageTexts(pdfOf(text).bytes))[0]).toContain("DRAFT");
    const tiled = await watermark([sample()], { kind: "text", text: "COPY", tile: true }, ctx());
    expect((await pageTexts(pdfOf(tiled).bytes))[0]!.match(/COPY/g)!.length).toBeGreaterThan(4);
    const img = await watermark([sample()], { kind: "image", scale: 0.3 }, ctx({ image: PNG }));
    expect(pdfOf(img).bytes.length).toBeGreaterThan(sample().bytes.length);
    await expect(watermark([sample()], { kind: "image" }, ctx())).rejects.toThrow(/Choose an image/);
  });
});

describe("metadata and security", () => {
  it("rewrites and strips metadata", async () => {
    const r = await metadata([sample()], { title: "Field report", author: "Ops", keywords: "a, b" }, ctx());
    const meta = await inspectMetadata(asInput(pdfOf(r)));
    expect(meta.title).toBe("Field report");
    expect(meta.author).toBe("Ops");
    // What isn't given stays, and an empty value clears.
    const later = asInput(pdfOf(await metadata([asInput(pdfOf(r))], { title: "Second", keywords: "" }, ctx())));
    expect(await inspectMetadata(later)).toMatchObject({ title: "Second", author: "Ops", keywords: "" });
    const stripped = await metadata([sample()], { strip: true }, ctx());
    expect((await inspectMetadata(asInput(pdfOf(stripped)))).title).toBe("");
  });

  it("protects with AES-256 and unlocks with the password", async () => {
    const locked = await protect([sample()], { userPassword: "open-sesame", permissions: ["printing"] }, ctx());
    const lockedFile = asInput(pdfOf(locked));
    await expect(pageTexts(lockedFile.bytes)).rejects.toThrow();
    expect((await pageTexts(lockedFile.bytes, "open-sesame"))[0]).toContain("Quarterly Field Report");
    await expect(unlock([lockedFile], { password: "nope" }, ctx())).rejects.toMatchObject({ code: "password_wrong" });
    await expect(unlock([lockedFile], {}, ctx())).rejects.toMatchObject({ code: "password_required" });
    const open = await unlock([lockedFile], { password: "open-sesame" }, ctx());
    expect((await pageTexts(pdfOf(open).bytes))[0]).toContain("Quarterly Field Report");
    // The unlocked file opens in pdf-lib without any password.
    expect((await load(pdfOf(open).bytes)).getPageCount()).toBe(4);
  });

  it("keeps working on an encrypted source and says the output is unprotected", async () => {
    const locked = asInput(pdfOf(await protect([sample()], { userPassword: "pw1234" }, ctx())));
    const r = await rotate([locked], { angle: 180, password: "pw1234" }, ctx());
    expect(r.report?.some((x) => x.label === "Protection")).toBe(true);
    expect((await load(pdfOf(r).bytes)).getPage(0).getRotation().angle).toBe(180);
  });
});

describe("forms", () => {
  it("reads, fills and exports fields", async () => {
    const form = fixture("form.pdf");
    const fields = await inspectForm(form);
    expect(fields.length).toBeGreaterThan(0);
    const text = fields.find((f) => f.type === "text")!;
    const box = fields.find((f) => f.type === "checkbox");
    const values: Record<string, unknown> = { [text.name]: "Ada Lovelace" };
    if (box) values[box.name] = true;
    const filled = await fillForm([form], { values }, ctx());
    const after = await inspectForm(asInput(pdfOf(filled)));
    expect(after.find((f) => f.name === text.name)!.value).toBe("Ada Lovelace");
    if (box) expect(after.find((f) => f.name === box.name)!.value).toBe(true);
    const exported = await exportForm([asInput(pdfOf(filled))], { format: "csv" }, ctx());
    expect(new TextDecoder().decode(exported.files[0]!.bytes)).toContain("Ada Lovelace");
    await expect(fillForm([form], { values: { nothing: "x" } }, ctx())).rejects.toThrow(/no field “nothing”. It has: /);
    const flat = await fillForm([form], { values, flatten: true }, ctx());
    expect(await inspectForm(asInput(pdfOf(flat)))).toHaveLength(0);
  });
});
