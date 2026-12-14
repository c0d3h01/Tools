# Page numbers

Add page numbers with control over format, starting number, position, font, size and opacity. Skip the cover if you like.

## When to use it

Number a merged document for easy reference.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `format` — Format (select). Choices: "n", "n-of-total", "page-n", "page-n-of-total", "roman".
- `start` — Start at (number).
- `position` — Position (select). Choices: "tl", "tc", "tr", "l", "c", "r", "bl", "bc", "br".
- `font` — Font (select). Choices: "Helvetica", "Times-Roman", "Courier".
- `fontSize` — Size (number).
- `color` — Colour (color).
- `opacity` — Opacity (range).
- `margin` — Distance from edge (number).
- `skipFirst` — Skip the first page (toggle).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Numbered PDF

## Local execution

Numbers are drawn as real text, so they stay sharp and searchable.

Open [Page numbers](https://tools.harshalsawant.com/en/tools/page-numbers/) or call the local MCP tool `page-numbers`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: pagination, numbering, footer, header, pages.
