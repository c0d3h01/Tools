import { realpathSync } from "node:fs";
import { realpath } from "node:fs/promises";
import { basename, dirname, isAbsolute, join, parse, relative, resolve } from "node:path";
import { McpServer, fromJsonSchema } from "@modelcontextprotocol/server";
import { serveStdio } from "@modelcontextprotocol/server/stdio";
import { ToolError, findTools, getTool, listTools, optionsSchema, resultFiles, runTool, saveFiles, type ToolResult } from "./node";
import type { JsonSchema, PackageTool } from "./catalog";
import { toolGuide } from "./guides";
import { describeTool } from "./schema";

/*
 * MCP server over stdio. By default it offers three tools (find, describe,
 * run) instead of fifty, which keeps an agent's context small; `--tools a,b`
 * offers those ones directly. It reads and writes only inside its root folders.
 */

type Reply = { content: { type: "text"; text: string }[]; isError?: boolean };
const reply = (text: string): Reply => ({ content: [{ type: "text", text }] });

/** Text results up to this size are included in the answer, so the agent needn't open the file. */
const INLINE = 40_000;

function readFlags(argv: string[]) {
  const roots: string[] = [];
  let direct: string[] = [];
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--root" && argv[i + 1]) roots.push(argv[++i]!);
    else if (argv[i] === "--tools" && argv[i + 1]) direct = argv[++i]!.split(",").map((s) => s.trim()).filter(Boolean);
    else throw new ToolError("invalid_input", "Usage: tools mcp [--root <folder>]... [--tools <id,id>]");
  }
  if (!roots.length) {
    if (process.cwd() === parse(process.cwd()).root) throw new ToolError("invalid_input", "Say which folder agents may use: tools mcp --root <folder>");
    roots.push(process.cwd());
  }
  const missing = direct.find((id) => !getTool(id));
  if (missing) throw new ToolError("invalid_input", `There is no tool “${missing}”.`);
  return { roots: roots.map((r) => realpathSync(resolve(r))), direct: direct.map((id) => getTool(id)!) };
}

/** A path with links followed, even when its last parts don't exist yet. */
async function real(path: string): Promise<string> {
  try {
    return await realpath(path);
  } catch {
    const parent = dirname(path);
    return parent === path ? path : join(await real(parent), basename(path));
  }
}

function describeResult(result: ToolResult, saved: string[]): string {
  const lines = [saved.length ? `Saved:\n${saved.map((p) => `- ${p}`).join("\n")}` : "No files were made."];
  if (result.report?.length) lines.push(result.report.map((r) => `${r.label}: ${r.value}`).join("\n"));
  if (result.text) lines.push(result.text);
  const [file, ...others] = resultFiles(result);
  if (file && !others.length && /^(text\/|application\/json)/.test(file.type)) {
    if (file.bytes.length <= INLINE) lines.push(`Contents of ${file.name}:\n${new TextDecoder().decode(file.bytes)}`);
    else lines.push(`${file.name} is too long to include here. Read it from the path above.`);
  }
  return lines.join("\n\n");
}

export function serve(argv: string[], version: string) {
  const { roots, direct } = readFlags(argv);

  const inside = async (path: string) => {
    const full = await real(isAbsolute(path) ? path : resolve(roots[0]!, path));
    const ok = roots.some((root) => {
      const r = relative(root, full);
      return r === "" || (!r.startsWith("..") && !isAbsolute(r));
    });
    if (!ok) throw new ToolError("invalid_input", `${path} is outside the folders this server may use: ${roots.join(", ")}.`);
    return full;
  };

  const run = async (tool: PackageTool, input: { files?: string[]; options?: Record<string, unknown>; outputFolder?: string; zip?: boolean }, signal?: AbortSignal): Promise<Reply> => {
    try {
      const files = await Promise.all((input.files ?? []).map(inside));
      const options = { ...input.options };
      for (const f of tool.fields) if (f.type === "asset" && typeof options[f.key] === "string") options[f.key] = await inside(options[f.key] as string);
      const folder = await inside(input.outputFolder ?? (files[0] ? dirname(files[0]) : roots[0]!));
      const result = await runTool(tool.id, files, options, { signal });
      return reply(describeResult(result, await saveFiles(result, folder, { zip: input.zip })));
    } catch (e) {
      return { ...reply(e instanceof Error ? e.message : String(e)), isError: true };
    }
  };

  const FILES: Record<string, JsonSchema> = {
    files: { type: "array", items: { type: "string" }, description: `Paths of the input files. Relative paths start from ${roots[0]}.` },
    outputFolder: { type: "string", description: "Folder for the results. Default: next to the first input file. Existing files are never replaced." },
    zip: { type: "boolean", description: "Save several results as one ZIP." },
  };
  const writes = { readOnlyHint: false, destructiveHint: false, idempotentHint: false, openWorldHint: false };
  const reads = { readOnlyHint: true, openWorldHint: false };

  serveStdio(() => {
    const server = new McpServer(
      { name: "tools", version },
      { instructions: "PDF, image and file tools that run on this machine; nothing is uploaded. Find a tool with find_tool, check its options with describe_tool, then call run_tool. Inputs are never changed: results are saved as new files." },
    );
    if (direct.length) {
      for (const tool of direct) {
        server.registerTool(
          tool.id.replaceAll("-", "_"),
          {
            title: tool.name,
            description: describeTool(tool),
            inputSchema: fromJsonSchema<{ files?: string[]; options?: Record<string, unknown>; outputFolder?: string; zip?: boolean }>({
              type: "object",
              properties: { ...(tool.maxFiles ? { files: FILES.files } : {}), options: optionsSchema(tool), outputFolder: FILES.outputFolder, zip: FILES.zip },
              required: [...(tool.minFiles && !tool.allowNoInput ? ["files"] : []), ...(optionsSchema(tool).required ? ["options"] : [])],
              additionalProperties: false,
            } as never),
            annotations: writes,
          },
          (input, ctx) => run(tool, input, ctx.mcpReq.signal),
        );
      }
      return server;
    }

    server.registerTool(
      "find_tool",
      {
        title: "Find a tool",
        description: "Find the right tool for a task with PDFs, pictures, Office files, ZIP, JSON, CSV or QR codes. Leave out `task` to list every tool.",
        inputSchema: fromJsonSchema<{ task?: string }>({ type: "object", properties: { task: { type: "string", description: "What to do, in a few words, such as “make a PDF smaller”." } }, additionalProperties: false }),
        annotations: reads,
      },
      ({ task }) => {
        const found = task ? findTools(task, 6) : listTools();
        if (!found.length) return reply("No tool matches that. Call find_tool without a task to see them all.");
        return reply(found.map((t) => `${t.id}: ${task ? describeTool(t) : t.use}`).join("\n"));
      },
    );
    server.registerTool(
      "describe_tool",
      {
        title: "Describe a tool",
        description: "What one tool does, what it can't do, and every option it takes. Read this before running a tool for the first time.",
        inputSchema: fromJsonSchema<{ tool: string }>({ type: "object", properties: { tool: { type: "string", description: "Tool id from find_tool" } }, required: ["tool"], additionalProperties: false }),
        annotations: reads,
      },
      ({ tool: id }) => {
        const tool = getTool(id);
        return tool ? reply(toolGuide(tool)) : { ...reply(`There is no tool “${id}”. Use find_tool to see the ids.`), isError: true };
      },
    );
    server.registerTool(
      "run_tool",
      {
        title: "Run a tool",
        description: "Run one tool on files on this machine and save the results as new files. Returns their paths, and the contents of short text results.",
        inputSchema: fromJsonSchema<{ tool: string; files?: string[]; options?: Record<string, unknown>; outputFolder?: string; zip?: boolean }>({
          type: "object",
          properties: { tool: { type: "string", enum: listTools().map((t) => t.id) }, files: FILES.files, options: { type: "object", description: "The tool's options, as describe_tool lists them.", additionalProperties: true }, outputFolder: FILES.outputFolder, zip: FILES.zip },
          required: ["tool"],
          additionalProperties: false,
        } as never),
        annotations: writes,
      },
      ({ tool: id, ...input }, ctx) => run(getTool(id)!, input, ctx.mcpReq.signal),
    );
    return server;
  });
}
