# Edit metadata

Read and rewrite title, author, subject, creator and keywords, or strip them all. It shows exactly what changed.

## When to use it

Correct document properties shown by readers and search indexes.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `title` — Title (text).
- `author` — Author (text).
- `subject` — Subject (text).
- `creator` — Creator (text).
- `keywords` — Keywords (text). Comma-separated.
- `strip` — Remove all metadata instead (toggle). Clears every field, dates and producer included.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- PDF with updated metadata
- Before/after summary

## Local execution

The Info dictionary and XMP metadata are rewritten together so viewers agree.

Open [Edit metadata](https://tools.harshalsawant.com/en/tools/metadata/) or call the local MCP tool `metadata`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: properties, title, author, keywords, info, privacy.
