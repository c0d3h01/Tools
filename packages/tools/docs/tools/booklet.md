# PDF Booklet (`booklet`)

Reorder pages, two on each side of a sheet, so a double-sided print folds into a booklet.

**Input:** One file: .pdf.
**Output:** Booklet-imposed PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `binding` | `long` Long edge, `short` Short edge | `long` | Duplex flip. Match your printer's duplex setting. Short edge turns every back side upside down. |
| `paper` | `A4L` A4 landscape, `LetterL` Letter landscape, `A3L` A3 landscape | `A4L` | Sheet size. |
| `margin` | 0 to 30 | `0` | Gutter. In pt. |
| `guides` | `true` or `false` | `false` | Add fold guides. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("booklet", "report.pdf");
```

```sh
npx @c0d3h01/tools booklet report.pdf
```
