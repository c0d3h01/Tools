# Extract pages

Choose pages and receive a new PDF containing only those pages, in the order you list them.

## When to use it

Share selected pages without including the entire source document.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `pages` — Pages (pages, required). Pages to keep, in order. Leave empty to copy everything.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- New PDF with the selected pages

## Local execution

Pages are copied in the order you type, so “5, 1-3” puts page 5 first.

Open [Extract pages](https://tools.harshalsawant.com/en/tools/extract-pages/) or call the local MCP tool `extract-pages`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: pull, select, subset, copy pages.
