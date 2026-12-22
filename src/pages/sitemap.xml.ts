import type { APIRoute } from "astro";
import { TOOLS } from "~/catalog/tools";
import { LEGAL_PAGES } from "~/lib/site";

export const GET: APIRoute = ({ site }) => {
  const paths = ["/", "/tools/", "/about/", "/developers/", "/sponsor/", ...LEGAL_PAGES.map((l) => l.href), ...TOOLS.map((t) => `/tools/${t.id}/`)];
  const urls = paths.map((p) => `  <url><loc>${new URL(p, site)}</loc></url>`).join("\n");
  return new Response(`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`, {
    headers: { "Content-Type": "application/xml; charset=utf-8" },
  });
};
