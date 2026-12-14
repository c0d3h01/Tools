# PDF to PowerPoint

Render each page as a full-bleed slide and carry the page text into the speaker notes. Great for presenting a report.

## When to use it

Present PDF pages as slides in a meeting.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `dpi` — Slide resolution (select). Choices: 96, 150, 220.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- PPTX

## Local execution

Pages are rendered with pdf.js and packaged as a PresentationML deck sized to the first page.

Open [PDF to PowerPoint](https://tools.harshalsawant.com/en/tools/pdf-to-powerpoint/) or call the local MCP tool `pdf-to-powerpoint`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: pptx, powerpoint, slides, presentation, deck.
