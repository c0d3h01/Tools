# Make a ZIP

Put any files into one ZIP to email or upload them together. Photos and PDFs are stored as they are; text and documents are compressed.

## When to use it

Bundle multiple attachments into a single archive.

## Inputs

Files: any format. Count: 1–500.

- `name` — ZIP name (text).
- `level` — Compression (segment). Choices: "store", "normal", "max".

## Outputs

- ZIP

## Local execution

fflate builds the archive in a background thread. Files that are already compressed are stored without recompressing, which is faster and no bigger.

Open [Make a ZIP](https://tools.harshalsawant.com/en/tools/zip-files/) or call the local MCP tool `zip-files`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: zip, archive, compress files, folder, bundle, combine files, send files.
