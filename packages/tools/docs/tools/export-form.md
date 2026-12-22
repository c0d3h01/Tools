# Export form data (`export-form`)

List a PDF form's fields with their type, page and current value, as JSON or CSV.

**Input:** One file: .pdf.
**Output:** JSON or CSV file.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `format` | `json`, `csv` | `json` | Format. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("export-form", "form.pdf");
```

```sh
npx @c0d3h01/tools export-form form.pdf
```
