# Repair PDF (`repair`)

Rebuild a PDF that is damaged or won't open.

**Limits:** It can't bring back content that is missing from the file.

**Input:** One file: .pdf.
**Output:** Recovered PDF; Recovery notes.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("repair", "report.pdf");
```

```sh
npx @c0d3h01/tools repair report.pdf
```
