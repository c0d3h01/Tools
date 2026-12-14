# Word to PDF

Convert Word documents to PDF with headings, paragraphs, lists, tables, images and page breaks, set in selectable text.

## When to use it

Share a Word document with readers who do not have an office suite.

Legacy .doc, .rtf and OpenDocument files are not supported. Save as .docx first.

## Inputs

Files: .docx,application/vnd.openxmlformats-officedocument.wordprocessingml.document. Count: 1–1.

- `paper` — Paper (select). Choices: "auto", "a4", "letter", "legal", "a3", "a5".

## Outputs

- PDF

## Local execution

It reads the DOCX XML and typesets it with embedded fonts. Complex layouts (floating shapes, text boxes) are simplified.

Open [Word to PDF](https://tools.harshalsawant.com/en/tools/word-to-pdf/) or call the local MCP tool `word-to-pdf`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: docx, word, office, document.
