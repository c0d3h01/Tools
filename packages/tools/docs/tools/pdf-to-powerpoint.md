# PDF to PowerPoint (`pdf-to-powerpoint`)

Make a .pptx with each page as a full-slide picture and its text in the speaker notes.

**Limits:** The slides are pictures, so their text can't be edited. For editable text, use `pdf-to-word`.

**Input:** One file: .pdf.
**Output:** PPTX.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `dpi` | `96` 96 dpi · small file, `150` 150 dpi · balanced, `220` 220 dpi · sharp | `150` | Slide resolution. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-powerpoint", "report.pdf");
```

```sh
npx @c0d3h01/tools pdf-to-powerpoint report.pdf
```
