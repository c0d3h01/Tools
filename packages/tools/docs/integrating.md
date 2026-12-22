# Using Tools in your app

Every integration is one of three things: the library in a browser, the library in Node, or the `tools` command. None of them contacts a server.

The automated tests cover Node, the command line, MCP, and a Vite app in Chromium. The other setups here follow from how the package works, and haven't been tested in each framework.

## Web apps

Create the engine folder in whatever your site serves as static files, as part of your build:

```json
{ "scripts": { "prebuild": "tools assets public/tools-engine" } }
```

This works with any framework or bundler, because the engine is never bundled. Keep the folder out of git, and give it a long cache time only if its address changes with each version of the package.

**Server-side rendering (Next.js, Nuxt, SvelteKit, Astro).** Importing the package on the server gives the Node library, and in the browser the browser one. Call `runTool` in an event handler or an effect to keep the work on the visitor's device. Calling it in server code runs it on your server.

**Content Security Policy.** The engine needs `script-src 'self' 'wasm-unsafe-eval'`, and `worker-src 'self'` if you restrict workers.

**HTTPS.** Checksums and PDF passwords use the browser's cryptography, which only exists on `https://` and `localhost`.

**Progress and cancelling:**

```js
const controller = new AbortController();
await runTool("ocr", file, { language: "eng" }, {
  signal: controller.signal,
  onProgress: ({ value, label }) => console.log(value, label),
});
```

## Desktop and mobile apps

| App | How |
| --- | --- |
| Electron | The Node library in the main process or a utility process, or the browser library in the window. |
| Tauri, Capacitor, Ionic, Cordova | The browser library, with the engine folder among the app's web files. |
| React Native, Flutter, native iOS and Android | The browser library on a small page in a web view that the app serves to itself. Pass files in and out as messages. JavaScript engines in these apps have no WebAssembly or canvas of their own. |

Load the page over the framework's own scheme or a local address, not `file://`, where browsers refuse to start workers.

## Servers and other languages

From Node, Bun or Deno, call the library. From anything else, run the command and read its JSON:

```python
import json, subprocess

run = subprocess.run(
    ["npx", "@c0d3h01/tools", "pdf-to-text", "report.pdf", "-o", "out", "--json"],
    capture_output=True, text=True,
)
result = json.loads(run.stdout)
print(result["error"]["message"] if "error" in result else result["files"])
```

Give passwords in a file with `--options options.json`, not as an argument that other users of the machine can see.

## Workflows

GitHub Actions:

```yaml
- uses: actions/setup-node@v4
  with: { node-version: 22 }
- run: npx @c0d3h01/tools compress docs/manual.pdf --level high -o dist/manual.pdf
```

In n8n, Make, cron or a shell script, run the same command wherever the tool can execute one. Pin a version, such as `@c0d3h01/tools@0.1.0`, so a workflow doesn't change by itself.

## AI agents

**MCP.** See the [README](../README.md#for-ai-agents). Give each server the smallest folder that does the job.

**Your own agent loop.** Every tool comes with a description and a JSON Schema, which is what tool-calling models take:

```js
import { getTool, optionsSchema, runTool } from "@c0d3h01/tools";

const definitions = ["pdf-to-markdown", "compress", "merge"].map(getTool).map((tool) => ({
  name: tool.id.replaceAll("-", "_"),
  description: [tool.use, tool.avoid].filter(Boolean).join(" "),
  input_schema: optionsSchema(tool), // some model APIs call this field `parameters`
}));

// When the model calls one, choose the files yourself and pass on its options:
const result = await runTool(call.name.replaceAll("_", "-"), files, call.input);
```

If a call fails, give the model the error's `message`: it says what to change.

**Agents that read files.** Point them at [choosing.md](choosing.md), or copy `skills/tools` into the folder your agent loads skills from.
