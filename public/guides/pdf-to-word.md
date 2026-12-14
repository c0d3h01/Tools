# PDF to Word

Rebuild headings, paragraphs, bold and italic runs and page breaks as a Word document you can edit. Best results come from PDFs with a text layer.

## When to use it

Reuse PDF text in a word processor.

Scanned PDFs have no text. Run OCR first.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `images` — Include page images (toggle). Adds a picture of each page after its text, for layouts text alone cannot capture.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- DOCX

## Local execution

Text positions and font sizes from pdf.js are grouped into lines and paragraphs, then written as WordprocessingML.

Open [PDF to Word](https://tools.harshalsawant.com/en/tools/pdf-to-word/) or call the local MCP tool `pdf-to-word`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: docx, word, editable, convert, text.
