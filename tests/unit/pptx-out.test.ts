import { describe, expect, it } from "vitest";
import { writePptx } from "~/engine/office/write";
import { unzipOf } from "./helpers";

// 1×1 white JPEG.
const JPEG = Uint8Array.from(atob("/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wgALCAABAAEBAREA/8QAFBABAAAAAAAAAAAAAAAAAAAAAP/aAAgBAQABPxA="), (c) => c.charCodeAt(0));

describe("PDF → PowerPoint package", () => {
  const bytes = writePptx(
    [
      { image: JPEG, format: "jpg", notes: "First line\nSecond & <line>", width: 612, height: 792 },
      { image: JPEG, format: "jpg", notes: "", width: 792, height: 612 },
    ],
    { width: 612, height: 792 },
  );
  const files = unzipOf(bytes);
  const text = (name: string) => new TextDecoder().decode(files[name]!);

  it("writes speaker notes only for slides that have text", () => {
    expect(text("ppt/notesSlides/notesSlide1.xml")).toContain("<a:t>Second &amp; &lt;line&gt;</a:t>");
    expect(files["ppt/notesSlides/notesSlide2.xml"]).toBeUndefined();
    expect(text("ppt/slides/_rels/slide1.xml.rels")).toContain("notesSlide1.xml");
    expect(text("ppt/presentation.xml")).toContain("<p:notesMasterIdLst>");
    expect(text("[Content_Types].xml")).toContain("/ppt/notesSlides/notesSlide1.xml");
  });

  it("fits a landscape page into a portrait deck without stretching", () => {
    const xml = text("ppt/slides/slide2.xml");
    const [, cx, cy] = /<a:ext cx="(\d+)" cy="(\d+)"/.exec(xml)!;
    expect(Number(cx) / Number(cy)).toBeCloseTo(792 / 612, 2);
    expect(Number(cx)).toBe(612 * 12700);
  });
});
