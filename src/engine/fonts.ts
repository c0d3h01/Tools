import { type PDFDocument, type PDFFont, StandardFonts } from "@cantoo/pdf-lib";
import { vendorUrl } from "./vendored";

/** Unicode faces shipped in /vendor/fonts (Noto, OFL). */
type UnicodeFace = "NotoSans" | "NotoSansDevanagari" | "NotoSansArabic" | "NotoSansSC" | "NotoSansJP" | "NotoSansKR";
export type Family = "sans" | "serif" | "mono";

type Loader = (file: string) => Promise<Uint8Array>;

let loader: Loader = async (file) => {
  const base = (globalThis as { TOOLS_ASSET_BASE?: string }).TOOLS_ASSET_BASE ?? "";
  const res = await fetch(`${base}${vendorUrl(`fonts/${file}`)}`);
  if (!res.ok) throw new Error(`Font ${file} could not be loaded (${res.status}).`);
  return new Uint8Array(await res.arrayBuffer());
};

/** Lets tests read fonts from disk instead of fetching them. */
export function setFontLoader(fn: Loader) {
  loader = fn;
}

const fileCache = new Map<string, Promise<Uint8Array>>();
function fontBytes(face: UnicodeFace, bold: boolean): Promise<Uint8Array> {
  const file = `${face}-${bold ? 700 : 400}.ttf`;
  let p = fileCache.get(file);
  if (!p) {
    p = loader(file);
    p.catch(() => fileCache.delete(file));
    fileCache.set(file, p);
  }
  return p;
}

/** The Noto face that covers a character, or null for Latin-ish text. */
function faceFor(cp: number): UnicodeFace | null {
  if (cp >= 0x0900 && cp <= 0x097f) return "NotoSansDevanagari";
  if ((cp >= 0x0600 && cp <= 0x06ff) || (cp >= 0x0750 && cp <= 0x077f) || (cp >= 0xfb50 && cp <= 0xfdff) || (cp >= 0xfe70 && cp <= 0xfeff)) return "NotoSansArabic";
  if ((cp >= 0xac00 && cp <= 0xd7af) || (cp >= 0x1100 && cp <= 0x11ff) || (cp >= 0x3130 && cp <= 0x318f)) return "NotoSansKR";
  if (cp >= 0x3040 && cp <= 0x30ff) return "NotoSansJP";
  if ((cp >= 0x4e00 && cp <= 0x9fff) || (cp >= 0x3400 && cp <= 0x4dbf) || (cp >= 0x3000 && cp <= 0x303f) || (cp >= 0xff00 && cp <= 0xffef)) return "NotoSansSC";
  return null;
}

const STANDARD: Record<Family, [StandardFonts, StandardFonts, StandardFonts, StandardFonts]> = {
  sans: [StandardFonts.Helvetica, StandardFonts.HelveticaBold, StandardFonts.HelveticaOblique, StandardFonts.HelveticaBoldOblique],
  serif: [StandardFonts.TimesRoman, StandardFonts.TimesRomanBold, StandardFonts.TimesRomanItalic, StandardFonts.TimesRomanBoldItalic],
  mono: [StandardFonts.Courier, StandardFonts.CourierBold, StandardFonts.CourierOblique, StandardFonts.CourierBoldOblique],
};

export interface Segment {
  text: string;
  font: PDFFont;
}

/**
 * Picks fonts for text. Standard 14 fonts are used whenever every character
 * is in WinAnsi (tiny files, no embedding); otherwise the matching Noto face
 * is embedded and subset. CJK documents prefer Japanese glyphs when kana are
 * present anywhere in the text.
 */
export class FontBook {
  private standard = new Map<string, PDFFont>();
  private unicode = new Map<string, PDFFont>();
  private winAnsi: Set<number> | null = null;
  private fontkitReady = false;
  preferJapanese = false;

  constructor(private readonly doc: PDFDocument) {}

  async std(family: Family = "sans", bold = false, italic = false): Promise<PDFFont> {
    const name = STANDARD[family][(bold ? 1 : 0) + (italic ? 2 : 0)]!;
    let f = this.standard.get(name);
    if (!f) {
      f = await this.doc.embedFont(name);
      this.standard.set(name, f);
    }
    if (!this.winAnsi) this.winAnsi = new Set(f.getCharacterSet());
    return f;
  }

  private async noto(face: UnicodeFace, bold: boolean): Promise<PDFFont> {
    const key = `${face}-${bold}`;
    let f = this.unicode.get(key);
    if (!f) {
      if (!this.fontkitReady) {
        const fontkit = (await import("@cantoo/fontkit")).default;
        this.doc.registerFontkit(fontkit);
        this.fontkitReady = true;
      }
      f = await this.doc.embedFont(await fontBytes(face, bold), { subset: true });
      this.unicode.set(key, f);
    }
    return f;
  }

  /** Splits text into runs that each have a font able to draw them. */
  async segments(text: string, family: Family = "sans", bold = false, italic = false): Promise<Segment[]> {
    const std = await this.std(family, bold, italic);
    const ansi = this.winAnsi!;
    if (this.preferJapanese === false && /[぀-ヿ]/.test(text)) this.preferJapanese = true;
    const out: Segment[] = [];
    let current: { face: UnicodeFace | "std"; text: string } | null = null;
    const flush = async () => {
      if (!current || !current.text) return;
      out.push({ text: current.text, font: current.face === "std" ? std : await this.noto(current.face, bold) });
    };
    for (const ch of text) {
      const cp = ch.codePointAt(0)!;
      let face: UnicodeFace | "std";
      if (ansi.has(cp) || cp === 0x20) face = "std";
      else {
        face = faceFor(cp) ?? "NotoSans";
        if (face === "NotoSansSC" && this.preferJapanese) face = "NotoSansJP";
      }
      // Spaces and punctuation stay with the run they are in.
      if (current && face === "std" && current.face !== "std" && /[\s.,;:!?()\-'"]/.test(ch)) face = current.face;
      if (!current || current.face !== face) {
        await flush();
        current = { face, text: "" };
      }
      current.text += ch;
    }
    await flush();
    return out;
  }
}
