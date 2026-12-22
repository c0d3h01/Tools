# @c0d3h01/tools

50 PDF, image and file tools for your own app, scripts and AI agents: merge, split, compress, OCR, redact, convert, fill in forms, crop photos and more.

Everything runs on your side, in your user's browser or in your own process. There is no server, account, key or limit, and no file is uploaded.

| You are building | Use |
| --- | --- |
| A website or web app | [The library, in the browser](#in-a-web-page) |
| A server, script or desktop app | [The library, in Node, Bun or Deno](#in-node) |
| A workflow, or an app in another language | [The `tools` command](#on-the-command-line) |
| An AI agent | [The MCP server](#for-ai-agents), or the guides in [docs](docs/choosing.md) |

[Add Tools to your app](docs/integrating.md) is the step-by-step guide, with complete samples for web apps, plain HTML pages, Node, mobile and desktop apps, Python, GitHub Actions and AI agents.

## Install

> **Not on npm yet.** Until the first release, the `npm install` and `npx` commands with this name won't work. Build the package from this repository instead:
>
> ```sh
> git clone https://github.com/c0d3h01/Tools && cd Tools
> npm ci && npm run vendor && npm pack ./packages/tools
> npm install /path/to/Tools/c0d3h01-tools-0.1.0.tgz   # in your own project
> ```
>
> Then run `npx tools` where this page says `npx @c0d3h01/tools`.

```sh
npm install @c0d3h01/tools
```

Node 22 or later. The package is 21 MB with its fonts and English OCR, and about 140 MB once its libraries are installed. A website serves only the 21 MB engine folder, and a visitor downloads just the parts a tool needs. Add these only if you need them:

- Another OCR language: `npm install @tesseract.js-data/deu` (or `ara`, `chi_sim`, `fra`, `hin`, `ita`, `jpn`, `kor`, `mar`, `nld`, `por`, `rus`, `spa`, `tur`)
- Writing Chinese, Japanese or Korean text into a PDF: `npm install @expo-google-fonts/noto-sans-sc` (or `-jp`, `-kr`)

If one is missing, the error tells you which to install.

## In Node

```js
import { runTool, saveFiles } from "@c0d3h01/tools";

const result = await runTool("compress", "report.pdf", { level: "high" });
await saveFiles(result, "out");
```

A file can be a path, bytes, a `Blob` or `{ name, bytes }`. The result holds bytes too, so nothing has to touch the disk:

```js
const { files } = await runTool("pdf-to-markdown", { name: "upload.pdf", bytes });
const markdown = new TextDecoder().decode(files[0].bytes);
```

Tools run in your process, and a long OCR job blocks it. On a busy server, run them in a [worker thread](https://nodejs.org/api/worker_threads.html).

## In a web page

The engine has its own workers, WebAssembly and fonts, so your site serves it from a folder. Create that folder once, and again after each update:

```sh
npx tools assets public/tools-engine
```

Then call tools from any page:

```js
import { runTool } from "@c0d3h01/tools";

const file = document.querySelector("input[type=file]").files[0];
const { files } = await runTool("compress-image", file, { targetKB: 200 });
const url = URL.createObjectURL(new Blob([files[0].bytes], { type: files[0].type }));
```

If the folder isn't at `/tools-engine/`, say where it is: `configure({ engine: "/static/engine/" })`. It must be on the same origin as the page, because browsers don't start workers from another one. The import itself is small; the engine loads on the first run, and each tool fetches only what it needs.

## On the command line

```sh
npx @c0d3h01/tools find "smaller pdf"
npx @c0d3h01/tools compress report.pdf --level high -o small.pdf
npx @c0d3h01/tools split report.pdf --ranges "1-3, 4-10" -o parts
npx @c0d3h01/tools export-form form.pdf --json
```

`tools help <tool>` lists a tool's options. `--json` prints paths and details for a program to read. The exit code is 0 when it worked, 1 when the tool failed and 2 when the command was wrong.

## For AI agents

Add the MCP server to any client that takes a command:

```json
{
  "mcpServers": {
    "tools": { "command": "npx", "args": ["-y", "@c0d3h01/tools", "mcp", "--root", "/path/to/documents"] }
  }
}
```

The agent gets three tools: `find_tool`, `describe_tool` and `run_tool`. To offer some tools directly instead, add `--tools merge,compress,ocr`. The server reads and writes only inside its `--root` folders, and never replaces a file.

For an agent that reads files or writes code, [docs/choosing.md](docs/choosing.md) says which tool fits which job, and [docs/tools](docs/tools) has a page for each one. [skills/tools](skills/tools/SKILL.md) is the same as an agent skill.

## All of it

| | |
| --- | --- |
| `runTool(id, files, options, { signal, onProgress })` | Runs a tool. Resolves to `{ files, report, text, data }`. |
| `listTools()`, `getTool(id)`, `findTools(task)` | What there is, and what fits a task. |
| `optionsSchema(tool)` | JSON Schema of a tool's options, for forms and AI tool definitions. |
| `saveFiles(result, folder, { zip })` | Node: saves the results without replacing anything. |
| `configure({ engine })`, `warmTool(id)` | Browser: where the engine is, and loading it early. |

Options are typed and checked. An unknown option, a value out of range or one that would have no effect is refused, with a message that says what to send instead.

Failures are `ToolError`s with a `code`, such as `password_required`, and a `message` you can show to a person. [All codes](docs/choosing.md#when-a-tool-fails).

When a tool makes several files, the last one can be a ZIP of the others, marked `bundle: true`.

## Good to know

- The website can turn a web address into a PDF with a hosted browser. This package can't, because it never contacts a server: `html-to-pdf` typesets an HTML file on the device, without CSS layout.
- Results are for people to check, above all from `redact`, `ocr` and `pdf-to-excel`.
- It needs WebAssembly and canvas, so it doesn't run on edge runtimes such as Cloudflare Workers.

Apache-2.0. Fonts and libraries keep their own licences: see THIRD_PARTY_NOTICES.md.
