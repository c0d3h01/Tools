# PDF to PDF/A

Add the identification, sRGB output intent and metadata PDF/A requires. If fonts are missing, rasterise the pages for a copy that is guaranteed self-contained.

## When to use it

Prepare a fixed visual copy for archiving. Validate conformance separately for regulated submissions.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `conformance` — Conformance (segment). Choices: "1B", "2B", "3B".
- `mode` — When fonts are not embedded (select). Choices: "auto", "preserve", "rasterize".
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- PDF/A document
- Font report

## Local execution

It checks every font. Fully embedded documents keep their text; others can be rendered to images at archival resolution.

Open [PDF to PDF/A](https://tools.harshalsawant.com/en/tools/pdfa/) or call the local MCP tool `pdfa`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: archive, long term, compliance, iso, preservation.
