# PDF to Word (`pdf-to-word`)

Rebuild a PDF's text as an editable .docx, with headings, paragraphs, bold and italics.

**Limits:** Exact layout isn't kept. A scanned PDF has no text: run `ocr` first.

**Input:** One file: .pdf.
**Output:** DOCX.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `images` | `true` or `false` | `false` | Include page images. Adds a picture of each page after its text, for layouts text alone cannot capture. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-word", "report.pdf");
```

```sh
npx @c0d3h01/tools pdf-to-word report.pdf
```
