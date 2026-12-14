# Protect PDF

Encrypt with AES-256 and choose exactly what readers may do: print, copy, edit, annotate or fill forms.

## When to use it

Require a password to open a sensitive PDF.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `userPassword` — Open password (password, required). Share this with the people who should read it.
- `ownerPassword` — Owner password (password). Leave empty to generate a strong one automatically.
- `permissions` — Allow readers to (checks). Choices: "printing", "copying", "modifying", "annotating", "fillingForms", "documentAssembly", "contentAccessibility".

## Outputs

- Encrypted PDF

## Local execution

Encryption runs locally with Web Crypto random keys. Your password never leaves this page.

Open [Protect PDF](https://tools.harshalsawant.com/en/tools/protect/) or call the local MCP tool `protect`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: password, encrypt, lock, permissions, secure, aes.
