# PDF to Markdown

Turn headings, lists and paragraphs into Markdown. Heading levels come from font sizes; bullets and numbered lists are recognised.

## When to use it

Bring a PDF into a Markdown editor or knowledge base.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Markdown file

## Local execution

The same layout analysis as PDF to Word, written as CommonMark.

Open [PDF to Markdown](https://tools.harshalsawant.com/en/tools/pdf-to-markdown/) or call the local MCP tool `pdf-to-markdown`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: md, markdown, docs, wiki, notes.
