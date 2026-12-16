import { isCoreError } from "../core";
import { ToolError } from "../errors";
import { unzipBytes } from "../util/zip";
import { attr, children, parseXml, type XNode } from "../util/xml";

/** An Office Open XML package (DOCX, PPTX, XLSX): a ZIP of XML parts with relationships. */
export class OoxmlPackage {
  private readonly files: Record<string, Uint8Array>;
  private readonly xmlCache = new Map<string, XNode | null>();

  constructor(bytes: Uint8Array, what: string) {
    try {
      this.files = Object.fromEntries(unzipBytes(bytes, { maxTotal: 1024 * 1024 * 1024 }).map((f) => [f.path, f.bytes]));
    } catch (e) {
      if (isCoreError(e, "zip_too_large") || isCoreError(e, "zip_too_many")) {
        throw new ToolError("too_large", `This ${what} document unpacks to more than 1 GB, too much for a browser tab. Remove large pictures or media from it and try again.`);
      }
      throw new ToolError("invalid_input", `This file is not a valid ${what} document. Legacy binary formats (.doc, .ppt, .xls) are not supported — save it in the modern format first.`);
    }
  }

  has(path: string) {
    return path in this.files;
  }

  bytes(path: string): Uint8Array | undefined {
    return this.files[path];
  }

  xml(path: string): XNode | null {
    if (!this.xmlCache.has(path)) {
      const b = this.files[path];
      this.xmlCache.set(path, b ? parseXml(new TextDecoder().decode(b)) : null);
    }
    return this.xmlCache.get(path)!;
  }

  /** Relationship id → absolute part path (or external URL) for a part. */
  rels(part: string): Map<string, { target: string; type: string; external: boolean }> {
    const dir = part.includes("/") ? part.slice(0, part.lastIndexOf("/")) : "";
    const name = part.slice(part.lastIndexOf("/") + 1);
    const doc = this.xml(`${dir ? `${dir}/` : ""}_rels/${name}.rels`);
    const map = new Map<string, { target: string; type: string; external: boolean }>();
    for (const r of children(root(doc), "Relationship")) {
      const id = r.attrs.Id;
      const target = attr(r, "Target") ?? "";
      const external = attr(r, "TargetMode") === "External";
      if (!id) continue;
      map.set(id, { target: external ? target : resolvePath(dir, target), type: (attr(r, "Type") ?? "").split("/").pop() ?? "", external });
    }
    return map;
  }
}

function resolvePath(dir: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const parts = dir ? dir.split("/") : [];
  for (const seg of target.split("/")) {
    if (seg === "..") parts.pop();
    else if (seg && seg !== ".") parts.push(seg);
  }
  return parts.join("/");
}

/** Relationship id of an element (r:id), ignoring a plain "id" attribute. */
export function relId(node: XNode | undefined): string | undefined {
  if (!node) return undefined;
  const key = Object.keys(node.attrs).find((k) => k.endsWith(":id"));
  return key ? node.attrs[key] : undefined;
}

/** Root element of a parsed XML document. */
export function root(doc: XNode | null): XNode | undefined {
  return doc ? children(doc).find((c) => c.name) : undefined;
}

export const EMU_PER_PT = 12700;
export const TWIP_PER_PT = 20;

export function hex(value: string | undefined): [number, number, number] | undefined {
  if (!value || !/^[0-9a-f]{6}$/i.test(value)) return undefined;
  const n = parseInt(value, 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

/** Image media types Tools can place: PNG and JPEG directly, others after conversion. */
export function mediaFormat(bytes: Uint8Array): "png" | "jpg" | null {
  if (bytes[0] === 0x89 && bytes[1] === 0x50) return "png";
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return "jpg";
  return null;
}
