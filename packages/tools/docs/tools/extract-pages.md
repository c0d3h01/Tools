# Extract pages (`extract-pages`)

Make one PDF from the listed pages, in the order listed. This is also how to reorder pages.

**Limits:** For one file per range, use `split`.

**Input:** One file: .pdf.
**Output:** New PDF with the selected pages.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `pages` | `1-3, 8` | **required** | Pages. Page numbers from 1, such as “1-3, 8”. Pages to keep, in order. Leave empty to copy everything. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("extract-pages", "report.pdf", { pages: "5, 1-3" });
```

```sh
npx @c0d3h01/tools extract-pages report.pdf --pages '5, 1-3'
```
