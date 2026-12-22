# Split PDF (`split`)

Cut one PDF into several files: by page ranges, every page, every N pages, or top-level bookmarks.

**Limits:** To get a single PDF with chosen pages, use `extract-pages`.

**Input:** One file: .pdf.
**Output:** Separate PDFs; ZIP archive when there is more than one part.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `mode` | `ranges` Page ranges, `each` Every page, `every` Every N pages, `bookmarks` | `ranges` | Split by. |
| `ranges` | text | none | Ranges. Comma-separated pages or ranges. Each range becomes a file. Needed when `mode` is `ranges`. |
| `every` | 1 to 500 | `2` | Pages per file. Only when `mode` is `every`. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("split", "report.pdf", { ranges: "1-3, 4-10" });
```

```sh
npx @c0d3h01/tools split report.pdf --ranges '1-3, 4-10'
```
