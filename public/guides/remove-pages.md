# Remove pages

Name the pages to delete and it rebuilds the document around them. Everything else stays exactly where it was.

## When to use it

Discard blank scans or an obsolete appendix while keeping the other pages.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `pages` — Pages (pages, required). Pages to delete. Use commas for lists and dashes for ranges.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Edited PDF

## Local execution

The remaining pages are copied into a fresh document, which also drops resources only the deleted pages used.

Open [Remove pages](https://tools.harshalsawant.com/en/tools/remove-pages/) or call the local MCP tool `remove-pages`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: delete, drop, pages, trim.
