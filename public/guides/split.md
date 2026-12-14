# Split PDF

Break a PDF into ranges, single pages, fixed-size chunks, or top-level bookmarks. Multi-part results arrive with a ZIP for one-click download.

## When to use it

Send individual chapters or split a large packet for separate recipients.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `mode` — Split by (segment). Choices: "ranges", "each", "every", "bookmarks".
- `ranges` — Ranges (text, required). Comma-separated pages or ranges. Each range becomes a file.
- `every` — Pages per file (number).
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Separate PDFs
- ZIP archive when there is more than one part

## Local execution

Each part is a new document built from copied pages; the original is untouched.

Open [Split PDF](https://tools.harshalsawant.com/en/tools/split/) or call the local MCP tool `split`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: separate, divide, extract, chunks, ranges.
