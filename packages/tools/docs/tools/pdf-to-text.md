# PDF to text (`pdf-to-text`)

Get a PDF's text in reading order. The usual choice for searching, summarising or indexing.

**Limits:** To keep headings and lists, use `pdf-to-markdown`. A scanned PDF needs `ocr` first.

**Input:** One file: .pdf.
**Output:** TXT.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `pageMarkers` | `true` or `false` | `true` | Add page markers. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-text", "report.pdf");
```

```sh
npx @c0d3h01/tools pdf-to-text report.pdf
```
