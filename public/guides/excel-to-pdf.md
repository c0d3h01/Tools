# Excel to PDF

Convert XLSX or CSV to paginated PDF tables. Wide sheets are split across pages with repeated headers; every sheet gets its own section.

## When to use it

Create a printable snapshot of tabular data.

## Inputs

Files: .xlsx,.csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,text/csv. Count: 1–1.

- `paper` — Paper (select). Choices: "a4", "letter", "legal", "a3", "a5".
- `landscape` — Landscape (toggle).
- `gridlines` — Print gridlines (toggle).

## Outputs

- PDF

## Local execution

Cell values, number formats and column widths are read from the workbook and typeset as tables.

Open [Excel to PDF](https://tools.harshalsawant.com/en/tools/excel-to-pdf/) or call the local MCP tool `excel-to-pdf`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: xlsx, csv, spreadsheet, office, table.
