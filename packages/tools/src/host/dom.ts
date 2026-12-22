import { parse, type DefaultTreeAdapterTypes } from "parse5";

/*
 * The small part of the DOM that HTML to PDF reads, over parse5, which
 * parses HTML exactly as browsers do.
 */

type Parsed = DefaultTreeAdapterTypes.ChildNode | DefaultTreeAdapterTypes.Document;

class DomNode {
  readonly childNodes: DomNode[];
  constructor(private readonly node: Parsed) {
    this.childNodes = "childNodes" in node ? node.childNodes.map((n) => new DomNode(n)) : [];
  }
  get nodeType() {
    return this.node.nodeName === "#text" ? 3 : "tagName" in this.node ? 1 : 8;
  }
  get tagName() {
    return "tagName" in this.node ? this.node.tagName.toUpperCase() : "";
  }
  get children() {
    return this.childNodes.filter((n) => n.nodeType === 1);
  }
  get textContent(): string {
    if (this.node.nodeName === "#text") return (this.node as DefaultTreeAdapterTypes.TextNode).value;
    return this.childNodes.map((n) => n.textContent).join("");
  }
  getAttribute(name: string): string | null {
    return ("attrs" in this.node && this.node.attrs.find((a) => a.name === name)?.value) || null;
  }
  /** By tag name only. */
  querySelectorAll(tag: string): DomNode[] {
    return this.children.flatMap((c) => [...(c.tagName === tag.toUpperCase() ? [c] : []), ...c.querySelectorAll(tag)]);
  }
}

export class DOMParser {
  parseFromString(html: string) {
    const root = new DomNode(parse(html));
    return { body: root.querySelectorAll("body")[0], title: (root.querySelectorAll("title")[0]?.textContent ?? "").replace(/\s+/g, " ").trim() };
  }
}
