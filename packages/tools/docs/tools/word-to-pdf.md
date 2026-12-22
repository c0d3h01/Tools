# Word to PDF (`word-to-pdf`)

Convert a .docx file to a PDF with selectable text.

**Limits:** It typesets the document again, so floating shapes and text boxes are simplified. It can't read .doc, .rtf or .odt.

**Input:** One file: .docx.
**Output:** PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `paper` | `auto` From document, `a4`, `letter`, `legal`, `a3`, `a5` | `auto` | Paper. |

## Example

```js
const result = await runTool("word-to-pdf", "letter.docx");
```

```sh
npx @c0d3h01/tools word-to-pdf letter.docx
```
