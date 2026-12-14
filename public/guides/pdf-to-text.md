# PDF to text

Extract a clean, reading-order text transcript with page markers. Useful for notes, indexing and scripts.

## When to use it

Extract plain text for indexing or editing.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `pageMarkers` — Add page markers (toggle).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- TXT

## Local execution

pdf.js text runs are ordered into lines and paragraphs; hyphenated line breaks are joined.

Open [PDF to text](https://tools.harshalsawant.com/en/tools/pdf-to-text/) or call the local MCP tool `pdf-to-text`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: txt, plain text, extract, copy, content.
