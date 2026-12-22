# Add Tools to your app

Put any of the 50 tools inside your own website, app, script or AI agent. The work happens on your side, in your user's browser or in your own process. There is no API key, account or limit, and no file reaches a Tools server.

## Choose your setup

| You are building | Start with |
| --- | --- |
| A website with a build step (React, Next.js, Vue, Svelte, Angular) | [Web apps](#web-apps) |
| A plain HTML page, or a site builder that takes custom HTML | [Pages without a build step](#pages-without-a-build-step) |
| A server, script or desktop app in JavaScript | [Node](#node) |
| A mobile app | [Mobile and desktop apps](#mobile-and-desktop-apps) |
| Anything in Python, PHP, Go or another language | [Other languages](#other-languages) |
| A scheduled job or pipeline | [Workflows](#workflows) |
| An AI agent | [AI agents](#ai-agents) |

## Install

You need Node 22 or later. The package isn't on npm yet, so build it from the repository first:

```sh
git clone https://github.com/c0d3h01/Tools
cd Tools
npm ci
npm run vendor
npm pack ./packages/tools
```

That makes a `.tgz` file. Install it in your own project:

```sh
npm install /path/to/Tools/c0d3h01-tools-0.1.0.tgz
```

Your project now has the library, `@c0d3h01/tools`, and a command. Run the command inside your project as `npx tools`. To see that it works:

```sh
npx tools qr-code --text "https://example.com" -o qr
```

## Web apps

**1. Copy the engine into your public files.** It's a folder of code, WebAssembly and fonts that your site serves itself. Do it on every build, so it always matches the installed version:

```json
{
  "scripts": {
    "prebuild": "tools assets public/tools-engine",
    "predev": "tools assets public/tools-engine"
  }
}
```

Add `public/tools-engine` to `.gitignore`.

**2. Call a tool when the visitor chooses a file.** This is a whole React component, and the same `runTool` call works in any framework:

```jsx
"use client";
import { useState } from "react";
import { runTool } from "@c0d3h01/tools";

export default function CompressPdf() {
  const [status, setStatus] = useState("");
  const [link, setLink] = useState(null);

  async function compress(event) {
    const file = event.target.files[0];
    if (!file) return;
    setLink(null);
    try {
      const result = await runTool("compress", file, { level: "balanced" }, {
        onProgress: ({ label }) => setStatus(label),
      });
      const [output] = result.files;
      setLink({ name: output.name, url: URL.createObjectURL(new Blob([output.bytes], { type: output.type })) });
      setStatus("Done");
    } catch (error) {
      setStatus(error.message);
    }
  }

  return (
    <div>
      <label>Choose a PDF <input type="file" accept=".pdf" onChange={compress} /></label>
      <p role="status">{status}</p>
      {link && <a href={link.url} download={link.name}>Download {link.name}</a>}
    </div>
  );
}
```

**3. Check two settings on your server.**

- Serve the site over `https://`. Checksums and PDF passwords use browser features that exist only there and on `localhost`.
- If you send a Content Security Policy, allow `script-src 'self' 'wasm-unsafe-eval'` and `worker-src 'self'`.

If the engine is somewhere else, call `configure({ engine: "/static/engine/" })` before the first tool. It has to be on the same origin as the page.

With server-side rendering, call `runTool` in an event handler, as above. Code that runs on the server uses the Node library, so the file would be processed on your server.

## Pages without a build step

Copy the engine once, then upload the `tools-engine` folder to the root of your site:

```sh
npx tools assets tools-engine
```

Add this to the page:

```html
<label>Choose a photo <input type="file" id="photo" accept="image/*"></label>
<p id="status" role="status"></p>

<script type="module">
  import { runTool } from "/tools-engine/tools.js";

  const status = document.getElementById("status");
  document.getElementById("photo").addEventListener("change", async (event) => {
    const file = event.target.files[0];
    if (!file) return;
    status.textContent = "Working";
    try {
      const { files } = await runTool("compress-image", file, { targetKB: 200 });
      const link = document.createElement("a");
      link.href = URL.createObjectURL(new Blob([files[0].bytes], { type: files[0].type }));
      link.download = files[0].name;
      link.textContent = `Download ${files[0].name}`;
      status.replaceChildren(link);
    } catch (error) {
      status.textContent = error.message;
    }
  });
</script>
```

Open the page from your site or a local server. Opened as a `file://` address, browsers refuse to load the engine.

## Node

```js
import { runTool, saveFiles } from "@c0d3h01/tools";

const merged = await runTool("merge", ["cover.pdf", "report.pdf"]);
const small = await runTool("compress", merged.files[0], { level: "high" });
console.log(await saveFiles(small, "out"));
```

A file can be a path, bytes, a `Blob` or `{ name, bytes }`. The files of one result go straight into the next tool, as here, without touching the disk.

**On a web server**, take the upload as bytes, never as a path that the visitor chose, and limit its size:

```js
import { createServer } from "node:http";
import { ToolError, runTool } from "@c0d3h01/tools";

const LIMIT = 20 * 1024 * 1024;

createServer(async (request, response) => {
  try {
    const parts = [];
    let size = 0;
    for await (const part of request) {
      size += part.length;
      if (size > LIMIT) throw new ToolError("too_large", "Choose a file under 20 MB.");
      parts.push(part);
    }
    const { files } = await runTool("pdf-to-markdown", { name: "upload.pdf", bytes: Buffer.concat(parts) });
    response.writeHead(200, { "Content-Type": files[0].type }).end(files[0].bytes);
  } catch (error) {
    const known = error instanceof ToolError;
    response.writeHead(known ? 400 : 500, { "Content-Type": "application/json", Connection: "close" });
    response.end(JSON.stringify({ code: known ? error.code : "failed", message: known ? error.message : "Something went wrong." }));
  }
}).listen(3000, "127.0.0.1");
```

Tools use the processor of the thread they run in. On a busy server, run them in [worker threads](https://nodejs.org/api/worker_threads.html), so that other requests don't wait.

## Mobile and desktop apps

| App | How |
| --- | --- |
| Electron | Use the Node library in the main process, or in a utility process for long jobs. |
| Tauri, Capacitor, Ionic | Follow [Web apps](#web-apps). The engine folder goes with the app's web files. |
| React Native, Flutter, native iOS and Android | Follow [Pages without a build step](#pages-without-a-build-step) and show that page in a web view. Send files in and out as Base64 messages. |

In a web view, load the page over the app's own scheme or a local address, not `file://`. React Native and Flutter can't run the library directly, because their own engines have no WebAssembly and canvas.

## Other languages

Run the command with `--json` and read its answer. In Python:

```python
import json
import subprocess

run = subprocess.run(
    ["npx", "tools", "pdf-to-text", "report.pdf", "-o", "out", "--json"],
    capture_output=True, text=True,
)
answer = json.loads(run.stdout)
if "error" in answer:
    raise SystemExit(answer["error"]["message"])
print(answer["files"])
```

Run it in the folder where you installed the package. Pass the arguments as a list, as here, and never join a visitor's text into one command.

## Workflows

Add the package to the project's `package.json`, and any system that runs commands can use it. In GitHub Actions:

```yaml
- uses: actions/checkout@v4
- uses: actions/setup-node@v4
  with:
    node-version: 22
- run: npm ci
- run: npx tools compress docs/manual.pdf --level high -o dist/manual.pdf
```

The same line works in cron, a Makefile, or a workflow tool that you host yourself and that can run commands. The exit code is 0 when it worked, 1 when the tool failed and 2 when the command was wrong.

Put a password in a file and pass `--options options.json`, because other users of a machine can see a command's arguments.

## AI agents

**With MCP.** Add the server to your agent's settings. Give it the smallest folder that does the job, because it can read and write there and nowhere else:

```json
{
  "mcpServers": {
    "tools": {
      "command": "/path/to/your-project/node_modules/.bin/tools",
      "args": ["mcp", "--root", "/path/to/documents"]
    }
  }
}
```

The agent then finds a tool, reads its options and runs it, with `find_tool`, `describe_tool` and `run_tool`.

**In your own agent.** Each tool comes with a description and a JSON Schema, which is what models that call tools need:

```js
import { getTool, optionsSchema, runTool } from "@c0d3h01/tools";

export const definitions = ["pdf-to-markdown", "compress", "merge"].map(getTool).map((tool) => ({
  name: tool.id.replaceAll("-", "_"),
  description: [tool.use, tool.avoid].filter(Boolean).join(" "),
  input_schema: optionsSchema(tool), // some model APIs call this field "parameters"
}));

// When the model calls a tool, you choose the files and pass on its options.
export async function answer(call, files) {
  try {
    return await runTool(call.name.replaceAll("_", "-"), files, call.input);
  } catch (error) {
    return { error: error.message }; // give this to the model: it says what to change
  }
}
```

**With files it can read.** Point the agent at [Choosing a tool](https://www.tools.harshalsawant.com/guides/choosing.md), which lists every tool, its limits and its own page. For agents that load skills, copy `skills/tools` from the package.

## Find a tool and its options

Every tool has an id, such as `compress` or `pdf-to-word`. [Choosing a tool](https://www.tools.harshalsawant.com/guides/choosing.md) has them all, or ask the command:

```sh
npx tools find "make a pdf smaller"
npx tools help compress
```

In code, `listTools()`, `findTools("make a pdf smaller")` and `optionsSchema(tool)` give the same, for building your own forms.

## When something goes wrong

A failure is a `ToolError` with a `code` for your program and a `message` you can show to a person.

| What you see | What to do |
| --- | --- |
| `password_required` or `password_wrong` | Ask for the password, then run the tool again with the `password` option. |
| `invalid_input` | Fix the option or file that the message names. |
| `not_pdf` or `damaged` | Try the `repair` tool, or get the file again. |
| `empty` | A scanned PDF has no text yet. Run `ocr` first. |
| "The Tools engine isn't at…" | Create the engine folder with `tools assets`, and check its address. |
| A message that a font or language isn't installed | Install the package it names. In a browser, copy the engine again afterwards. |

To stop a job, pass `{ signal }` from an `AbortController` after the options.

## Before you ship

- **Check results that matter.** Redaction, OCR and table extraction need a person to look at them.
- **Offer `html-to-pdf` for simple documents only.** It typesets the text, tables and pictures of an HTML file, without its CSS, and can't open a web address.
- **Keep the licence notices.** Tools is Apache-2.0, and its fonts and libraries are listed in `THIRD_PARTY_NOTICES.md` in the package.
- **Test in the browsers and devices your users have.** Our own tests run the package in Node, on the command line, over MCP and in Chromium.

Something missing or unclear? [Open an issue](https://github.com/c0d3h01/Tools/issues/new/choose).
