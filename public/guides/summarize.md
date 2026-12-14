# Summarize PDF

Produce a short, medium or long summary in paragraphs or bullets. Keep key sentences in their original order.

## When to use it

Preview a long report with the original sentences preserved.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `length` — Length (segment). Choices: "short", "medium", "long".
- `style` — Style (segment). Choices: "paragraphs", "bullets".
- `pages` — Pages (pages). Summarise only part of the document, if you like.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Summary shown on the page
- Summary as PDF and Markdown

## Local execution

A local algorithm ranks sentences by word frequency and removes similar passages.

Open [Summarize PDF](https://tools.harshalsawant.com/en/tools/summarize/) or call the local MCP tool `summarize`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: summary, tldr, key points, abstract, notes.
