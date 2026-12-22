import type { APIRoute } from "astro";
import { groups, listTools } from "../../packages/tools/src/catalog";

/* What this site and its package offer, for AI agents: https://llmstxt.org */
export const GET: APIRoute = ({ site }) => {
  const url = (path: string) => new URL(path, site).href;
  const tools = listTools();
  const text = `# Tools

> ${tools.length} free, open-source tools for PDFs, pictures and files. They run on the device that uses them: in the browser on this site, or in your own app, scripts and agents with the \`@c0d3h01/tools\` package.

This site has no API for processing files. To run a tool from code, install the package: it isn't on npm yet, and its page says how to build it from the repository. It has a command (\`tools <tool> <files> --option value --json\`), a library for browsers and Node, and an MCP server (\`tools mcp --root <folder>\`).

- [Choosing a tool](${url("/guides/choosing.md")}): which tool fits which job, limits, and what to do about errors
- [Add Tools to your app](${url("/developers/")}): setup for websites, servers, mobile apps, workflows and AI agents
- [Package](https://github.com/c0d3h01/Tools/tree/master/packages/tools): installing and calling it

${groups
  .map(
    (g) => `## ${g.name}

${tools
  .filter((t) => t.group === g.id)
  .map((t) => `- [${t.name}](${url(`/guides/${t.id}.md`)}): ${t.use}`)
  .join("\n")}`,
  )
  .join("\n\n")}
`;
  return new Response(text, { headers: { "Content-Type": "text/plain; charset=utf-8" } });
};
