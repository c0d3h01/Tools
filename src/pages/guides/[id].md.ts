import type { APIRoute, GetStaticPaths } from "astro";
import { getTool, listTools } from "../../../packages/tools/src/catalog";
import { chooseGuide, toolGuide } from "../../../packages/tools/src/guides";

/* The npm package's guides, as Markdown, for agents that read them from the web. Linked from /llms.txt. */
export const getStaticPaths: GetStaticPaths = () => ["choosing", ...listTools().map((t) => t.id)].map((id) => ({ params: { id } }));

export const GET: APIRoute = ({ params }) => {
  const tool = getTool(params.id!);
  const text = tool ? toolGuide(tool) : chooseGuide((id) => `${id}.md`);
  return new Response(text, { headers: { "Content-Type": "text/markdown; charset=utf-8" } });
};
