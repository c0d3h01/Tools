# Merge PDF

Drop two or more PDFs in the order you want them. It stitches them into one clean document and adds a bookmark for each source file.

## When to use it

Combine separately scanned chapters or invoices into one ordered document.

Use the arrows next to each file to set the order.

## Inputs

Files: .pdf,application/pdf. Count: 2–50.

- `addBookmarks` — Add file bookmarks (toggle). Create a navigable bookmark for each source document.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- One merged PDF

## Local execution

Pages are copied object-for-object with pdf-lib, so text stays selectable and nothing is re-rendered.

Open [Merge PDF](https://tools.harshalsawant.com/en/tools/merge/) or call the local MCP tool `merge`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: combine, join, append, concatenate.
