# Format JSON

Check that JSON is valid and see exactly where it breaks, then indent it to read or minify it to ship. Keys can be sorted for clean diffs.

## When to use it

Read a compact JSON response or check its syntax.

## Inputs

Optional files: .json,.geojson,.txt,application/json,text/plain. Count: 0–1.

- `text` — Or paste JSON (textarea).
- `mode` — Output (segment). Choices: "pretty", "minify".
- `indent` — Indent (segment). Choices: "2", "4", "tab".
- `sortKeys` — Sort keys A to Z (toggle).

## Outputs

- JSON

## Local execution

Parsed and printed by your browser's own JSON engine in a background thread.

Open [Format JSON](https://tools.harshalsawant.com/en/tools/format-json/) or call the local MCP tool `format-json`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: json, format, beautify, pretty print, minify, validate, lint, viewer, sort keys.
