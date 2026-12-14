import type { APIRoute } from "astro";
import { GROUPS, GROUP_MAP, POPULAR_TOOLS, TOOLS, toolHref } from "~/catalog/tools";
import type { Tool } from "~/catalog/types";
import type { SearchIndex } from "~/lib/search";

/*
 * The search panel's data, prerendered once and fetched on first use, so
 * the tool list isn't repeated as props in every page's HTML.
 */
const KINDS: [RegExp, string][] = [
  [/pdf/, "PDF"],
  [/image|jpe?g|png/, "Images"],
  [/docx/, "Word"],
  [/pptx/, "PowerPoint"],
  [/xlsx|csv/, "Excel or CSV"],
  [/html/, "HTML"],
];

function inputLabel(t: Tool, es: boolean): string {
  if (t.maxFiles === 0) return es?"Texto":"Text";
  const kinds = KINDS.filter(([re]) => re.test(t.accept)).map(([, k]) => es && k==="Images"?"Imágenes":k);
  const label = kinds.length ? kinds.join(", ") : es ? "Archivo" : t.accept ? "A file" : "Any file";
  if (!t.allowNoInput) return label;
  return es ? `${label} o texto` : `${label}, or pasted text`;
}

import {locale,paths} from "~/catalog/locale";
export function getStaticPaths(){ return paths() }
export const GET: APIRoute = ({url}) => {
  const {prefix,localize,t: translate,es} = locale(url.pathname);
  const index: SearchIndex = {
    groups: GROUPS.map(localize).map((g) => ({ id: g.id, name: g.name, label: g.label, count: TOOLS.filter((t) => t.group === g.id).length })),
    popular: POPULAR_TOOLS.map((t) => t.id),
    tools: TOOLS.map(localize).map((t) => ({
      id: t.id,
      href: prefix+toolHref(t.id),
      name: t.name,
      tagline: t.tagline,
      description: t.description,
      group: t.group,
      groupName: translate(GROUP_MAP[t.group].name),
      icon: t.icon,
      runtime: t.runtime,
      keywords: [t.short, ...t.keywords].join(" ").toLowerCase(),
      input: inputLabel(t,es),
      files: t.maxFiles === 0 ? 0 : t.multiple ? t.maxFiles : 1,
      outputs: t.outputs,
    })),
  };
  return new Response(JSON.stringify(index), { headers: { "Content-Type": "application/json; charset=utf-8" } });
};
