# PDF to Excel

Detect columns from text alignment and turn every page into a worksheet. Numbers land as numbers, ready to sort and sum.

## When to use it

Move tabular PDF data into a workbook for analysis.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `format` — Format (segment). Choices: "xlsx", "csv".
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- XLSX or CSV

## Local execution

Words are clustered into rows by baseline and into columns by shared edges.

Open [PDF to Excel](https://tools.harshalsawant.com/en/tools/pdf-to-excel/) or call the local MCP tool `pdf-to-excel`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: xlsx, excel, spreadsheet, table, data, csv.
