# PDF to Markdown (`pdf-to-markdown`)

Get a PDF's text as Markdown with headings and lists. The best choice when a language model will read it.

**Limits:** Tables come out as plain text: use `pdf-to-excel` for those. A scanned PDF needs `ocr` first.

**Input:** One file: .pdf.
**Output:** Markdown file.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-markdown", "report.pdf");
```

```sh
npx @c0d3h01/tools pdf-to-markdown report.pdf
```
