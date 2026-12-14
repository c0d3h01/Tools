# JSON to CSV

Turn a JSON array into a CSV that Excel, Numbers and Google Sheets open cleanly. Nested fields become columns such as address.city.

## When to use it

Analyze a list of JSON objects in spreadsheet software.

## Inputs

Optional files: .json,.txt,application/json,text/plain. Count: 0–1.

- `text` — Or paste JSON (textarea).
- `delimiter` — Separator (segment). Choices: ",", ";", "tab".
- `bom` — Excel-friendly accents (toggle). Adds a byte-order mark so Excel reads é, ü and non-Latin text correctly.

## Outputs

- CSV

## Local execution

Records are flattened in a background thread. Cells that a spreadsheet would run as formulas are made safe.

Open [JSON to CSV](https://tools.harshalsawant.com/en/tools/json-to-csv/) or call the local MCP tool `json-to-csv`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: json, csv, excel, spreadsheet, export, convert, table, api.
