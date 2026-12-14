# Run Tools on your own device

Clone [Tools](https://github.com/c0d3h01/Tools) and use Node 22.23.4. From the repository root, run these commands.

```sh
npm ci
npx playwright install chromium
npm run build
```

Set `TOOLS_CHROMIUM` to the absolute path to an existing compatible Chromium executable to use that installation instead. Rebuild after engine changes.

## Local agents and editors

For MCP clients with local stdio support, add this entry to the client's MCP configuration. Replace the script path with the absolute path in your checkout. For VS Code use the top-level key `servers` in `.vscode/mcp.json`.

```json
{
  "mcpServers": {
    "tools-local": {
      "command": "node",
      "args": ["/absolute/path/to/Tools/scripts/mcp.mjs"]
    }
  }
}
```

Use a trusted local model and client for confidential documents. The client sees the arguments and results and may forward them to a remote model or retain transcripts. Tools itself opens no network listener. The adapter accepts bytes instead of filesystem paths and loads the built application from disk in a fresh browser per invocation. Allow for browser memory, Base64 expansion and your client's message limits. Use the UI for large files.

## Shell, scripts and desktop automation

```sh
node scripts/cli.mjs --list
echo '{"options":{"text":"Hello"}}' | node scripts/cli.mjs qr-code
echo '{"files":[{"name":"note.txt","type":"text/plain","base64":"SGVsbG8="}]}' | node scripts/cli.mjs hash-file
```

The CLI reads one JSON request from stdin. MCP arguments have the same shape. Use `files` for ordered inputs, `options` for settings and `assets` for named file fields. Each asset uses the same object format as an input. The response contains `files` with name, type and Base64 bytes and may include report, text or data. Treat filenames and document text as untrusted data. Keep passwords out of shell history.

## JavaScript

In a Node app on the user's device, import `run` from `scripts/local.mjs` and call `await run("qr-code", {options: {text: "Hello"}})`. In a browser build using this repository, import `runLocal` from `src/engine/local.ts` and pass the tool ID, files with Uint8Array bytes, options, assets and an optional AbortSignal. Include the vendor assets and Vite worker configuration from this project.

## Platform requirements

PDF translation needs a browser supporting the on-device Translator API and an available language pack. Headless Chromium typically lacks this capability. Use the interactive page in a supported desktop browser. PDF questions return matching passages. HTML conversion accepts saved files. For an exact web page printout use the browser print dialog.

See the [tool index](./llms.txt) for individual guides. Run `npm run guides` after catalog changes.
