import type { APIRoute } from "astro";
import { GROUP_MAP, TOOLS, toolHref } from "~/catalog/tools";
import type { SearchTool } from "~/lib/search";

/* The search dialog's data, fetched on first use instead of sent with every page. */
export const GET: APIRoute = () => {
  const tools: SearchTool[] = TOOLS.map((t) => ({
    href: toolHref(t.id),
    name: t.name,
    tagline: t.tagline,
    description: t.description,
    keywords: [t.short, GROUP_MAP[t.group].name, ...t.keywords].join(" ").toLowerCase(),
  }));
  return new Response(JSON.stringify(tools), { headers: { "Content-Type": "application/json; charset=utf-8" } });
};
