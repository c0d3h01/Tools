# Repair PDF

Rebuild broken cross-reference tables and damaged object streams. It reports which recovery path worked.

## When to use it

Try rebuilding a damaged PDF that a viewer cannot open.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Recovered PDF
- Recovery notes

## Local execution

qpdf, compiled to WebAssembly, reconstructs the file in your browser; pdf-lib is the fallback.

Open [Repair PDF](https://tools.harshalsawant.com/en/tools/repair/) or call the local MCP tool `repair`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: fix, corrupt, damaged, recover, broken.
