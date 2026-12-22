# Compare PDF (`compare`)

Compare two versions of a PDF, older first: changed pixels are highlighted and added or removed words listed.

**Input:** 2 to 2 files: .pdf.
**Output:** Comparison PDF; Change report.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `dpi` | `90` Fast · 90 dpi, `110` Balanced · 110 dpi, `150` Detailed · 150 dpi | `110` | Comparison quality. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("compare", ["old.pdf", "new.pdf"]);
```

```sh
npx @c0d3h01/tools compare old.pdf new.pdf
```
