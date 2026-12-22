# PDF to Excel (`pdf-to-excel`)

Pull the tables in a PDF into an .xlsx (a sheet per page) or .csv file.

**Limits:** Columns are worked out from how text lines up, so check the result. A scanned PDF needs `ocr` first.

**Input:** One file: .pdf.
**Output:** XLSX or CSV.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `format` | `xlsx` Excel (.xlsx), `csv` | `xlsx` | Format. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-excel", "report.pdf", { format: "csv" });
```

```sh
npx @c0d3h01/tools pdf-to-excel report.pdf --format csv
```
