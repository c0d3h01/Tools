# Unlock PDF

Decrypt a password-protected PDF when you know the password, or drop owner-only restrictions from a file that opens without one.

## When to use it

Remove password protection from an authorized copy when you know the password.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `password` — Current password (password). Only needed when the PDF asks for a password to open.

## Outputs

- Unlocked PDF

## Local execution

Decryption happens in your browser; the password is used once and forgotten.

Open [Unlock PDF](https://tools.harshalsawant.com/en/tools/unlock/) or call the local MCP tool `unlock`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: decrypt, password, remove protection, open.
