# Export form data

Download every field name, type, page and current value as JSON or CSV. Useful for archiving submissions or moving data elsewhere.

## When to use it

Collect field values from a filled PDF for data processing.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `format` — Format (segment). Choices: "json", "csv".
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- JSON or CSV file

## Local execution

Field values are read directly from the AcroForm dictionary.

Open [Export form data](https://tools.harshalsawant.com/en/tools/export-form/) or call the local MCP tool `export-form`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: json, csv, fields, data, extract, archive.
