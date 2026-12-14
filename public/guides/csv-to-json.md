# CSV to JSON

Turn a CSV or TSV export into a JSON array of records, using the first row as keys. Numbers and true or false become real values.

## When to use it

Prepare spreadsheet records for a JSON import.

## Inputs

Optional files: .csv,.tsv,.txt,text/csv,text/tab-separated-values,text/plain. Count: 0–1.

- `text` — Or paste CSV (textarea).
- `header` — First row holds the column names (toggle).
- `types` — Turn numbers and true/false into values (toggle).
- `delimiter` — Separator (select). Choices: "auto", ",", ";", "tab", "|".

## Outputs

- JSON

## Local execution

A standards-compliant CSV reader handles quoted fields and line breaks inside cells; the separator is detected automatically.

Open [CSV to JSON](https://tools.harshalsawant.com/en/tools/csv-to-json/) or call the local MCP tool `csv-to-json`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: csv, tsv, json, convert, spreadsheet, records, api, excel to json.
