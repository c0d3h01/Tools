import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, extname, resolve } from "node:path";
import { ToolError, copyBrowserFiles, findTools, getTool, groups, listTools, optionsSchema, resultFiles, runTool, saveFiles } from "./node";
import type { PackageTool } from "./catalog";
import { chooseGuide, toolGuide } from "./guides";

declare const __VERSION__: string;

const HELP = `Tools: ${listTools().length} PDF, image and file tools that run on this machine.

  tools <tool> [files...] [--option value] [-o folder|file]
  tools list                     every tool
  tools find <task>              tools for a task, such as: tools find smaller pdf
  tools help <tool>              what a tool does, and its options
  tools guide                    how to choose a tool, as Markdown
  tools assets <folder>          the files a website needs to run Tools itself
  tools mcp [--root <folder>]    MCP server for AI agents, over stdio

When running a tool:
  -o, --out <path>       a folder, or a file name when there is one result (default: this folder)
  --options <file.json>  read options from a file, which keeps passwords out of your shell history
  --zip                  save several results as one ZIP
  --force                replace the file named by --out
  --json                 print the result as JSON
  -q, --quiet            print nothing but errors
`;

class UsageError extends Error {}

interface Args {
  files: string[];
  options: Record<string, unknown>;
  out: string;
  zip: boolean;
  force: boolean;
  json: boolean;
  quiet: boolean;
  help: boolean;
}

const camel = (s: string) => s.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());

async function readArgs(argv: string[], tool: PackageTool): Promise<Args> {
  const args: Args = { files: [], options: {}, out: ".", zip: false, force: false, json: false, quiet: false, help: false };
  const extras = new Set(tool.extras.map((e) => e.key));
  let fromFile: Record<string, unknown> = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (arg === "--") {
      args.files.push(...argv.slice(i + 1));
      break;
    }
    if (!arg.startsWith("-") || arg === "-") {
      args.files.push(arg);
      continue;
    }
    const [flag, inline] = arg.includes("=") ? [arg.slice(0, arg.indexOf("=")), arg.slice(arg.indexOf("=") + 1)] : [arg, undefined];
    const value = () => {
      const v = inline ?? argv[++i];
      if (v === undefined) throw new UsageError(`${flag} needs a value.`);
      return v;
    };
    if (flag === "-o" || flag === "--out") args.out = value();
    else if (flag === "--zip") args.zip = true;
    else if (flag === "--force") args.force = true;
    else if (flag === "--json") args.json = true;
    else if (flag === "-q" || flag === "--quiet") args.quiet = true;
    else if (flag === "-h" || flag === "--help") args.help = true;
    else if (flag === "--options") fromFile = await readJson(value(), "--options");
    else if (flag.startsWith("--")) {
      const key = camel(flag.slice(2));
      const toggle = (k: string) => tool.fields.find((f) => f.key === k)?.type === "toggle";
      const positive = key.startsWith("no") ? key.charAt(2).toLowerCase() + key.slice(3) : "";
      if (toggle(key)) args.options[key] = inline ?? (/^(true|false)$/.test(argv[i + 1] ?? "") ? argv[++i] : true);
      else if (positive && toggle(positive)) args.options[positive] = false;
      else if (extras.has(key)) args.options[key] = await readJson(value(), flag);
      else args.options[key] = value();
    } else throw new UsageError(`Unknown option ${flag}.`);
  }
  args.options = { ...fromFile, ...args.options };
  return args;
}

/** JSON given directly, or in a file. */
async function readJson(value: string, flag: string): Promise<Record<string, unknown>> {
  const text = /^\s*[[{]/.test(value) ? value : await readFile(value.replace(/^@/, ""), "utf8").catch(() => Promise.reject(new UsageError(`${flag}: there is no file at ${value}.`)));
  try {
    return JSON.parse(text) as Record<string, unknown>;
  } catch {
    throw new UsageError(`${flag} needs valid JSON.`);
  }
}

const print = (text: string): void => void process.stdout.write(text.endsWith("\n") ? text : `${text}\n`);
const row = (t: PackageTool) => `  ${t.id.padEnd(20)}${t.use}`;

async function run(tool: PackageTool, argv: string[]): Promise<void> {
  const args = await readArgs(argv, tool);
  if (args.help) return print(toolGuide(tool));
  // "-o name.pdf" names the file; anything else is a folder.
  const single = Boolean(extname(args.out)) && !args.out.endsWith("/");
  if (single && existsSync(args.out) && !args.force) throw new UsageError(`${args.out} already exists. Choose another name, or add --force to replace it.`);

  const controller = new AbortController();
  process.once("SIGINT", () => controller.abort());
  const live = process.stderr.isTTY && !args.json && !args.quiet;
  const result = await runTool(tool.id, args.files, args.options, {
    signal: controller.signal,
    onProgress: live ? (p) => process.stderr.write(`\r\u001b[K${p.value === undefined ? "" : `${Math.round(p.value * 100)}%  `}${p.label}`) : undefined,
  });
  if (live) process.stderr.write("\r\u001b[K");

  let saved: string[];
  if (single) {
    const files = resultFiles(result, { zip: args.zip || resultFiles(result).length > 1 });
    if (files.length !== 1 || (files[0]!.bundle && extname(args.out).toLowerCase() !== ".zip")) throw new UsageError(`This made ${resultFiles(result).length} files, so --out must be a folder or end in .zip.`);
    await mkdir(dirname(resolve(args.out)), { recursive: true });
    await writeFile(args.out, files[0]!.bytes);
    saved = [resolve(args.out)];
  } else saved = await saveFiles(result, args.out, { zip: args.zip });

  if (args.json) return print(JSON.stringify({ tool: tool.id, files: saved, report: result.report ?? [], ...(result.text ? { text: result.text } : {}), ...(result.data !== undefined ? { data: result.data } : {}) }, null, 2));
  if (args.quiet) return;
  for (const path of saved) print(path);
  for (const item of result.report ?? []) process.stderr.write(`${item.label}: ${item.value}\n`);
}

const need = (id: string | undefined): PackageTool => {
  const tool = id ? getTool(id) : undefined;
  if (tool) return tool;
  const near = id ? findTools(id.replaceAll("-", " "), 3).map((t) => t.id) : [];
  throw new UsageError(id ? `There is no tool “${id}”.${near.length ? ` Did you mean ${near.join(", ")}?` : ""} Run “tools list” to see them all.` : "Which tool? Run “tools list” to see them all.");
};

async function main(argv: string[]): Promise<void> {
  const [command, ...rest] = argv;
  const json = rest.includes("--json");
  switch (command) {
    case undefined:
    case "-h":
    case "--help":
      return print(HELP);
    case "-v":
    case "--version":
      return print(__VERSION__);
    case "help":
      return print(rest[0] ? toolGuide(need(rest[0])) : HELP);
    case "guide":
      return print(rest[0] ? toolGuide(need(rest[0])) : chooseGuide());
    case "list":
      if (json) return print(JSON.stringify(listTools().map((t) => ({ id: t.id, name: t.name, group: t.group, use: t.use, avoid: t.avoid, options: optionsSchema(t) })), null, 2));
      return print(groups.map((g) => `${g.name}\n${listTools().filter((t) => t.group === g.id).map(row).join("\n")}`).join("\n\n"));
    case "find": {
      const found = findTools(rest.filter((a) => a !== "--json").join(" "));
      if (json) return print(JSON.stringify(found.map((t) => ({ id: t.id, use: t.use, avoid: t.avoid })), null, 2));
      return print(found.length ? found.map(row).join("\n") : "No tool fits that. Run “tools list” to see them all.");
    }
    case "assets": {
      if (!rest[0]) throw new UsageError("Which folder? For example: tools assets public/tools-engine");
      const copied = await copyBrowserFiles(rest[0]);
      return print(`Copied the engine to ${copied.folder}\nOCR languages: ${copied.languages.join(", ")}\nChinese, Japanese and Korean fonts: ${copied.fonts.join(", ") || "none (install their packages first if you need them)"}`);
    }
    case "mcp":
      return (await import("./mcp")).serve(rest, __VERSION__);
    default:
      return run(need(command), rest);
  }
}

main(process.argv.slice(2)).catch((e: unknown) => {
  const usage = e instanceof UsageError;
  const code = e instanceof ToolError ? e.code : usage ? "usage" : "failed";
  const message = e instanceof Error ? e.message : String(e);
  if (process.argv.includes("--json")) print(JSON.stringify({ error: { code, message } }));
  else process.stderr.write(`${message}\n`);
  process.exitCode = usage ? 2 : 1;
});
