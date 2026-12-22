# Remove pages (`remove-pages`)

Delete the listed pages and keep the rest in order.

**Limits:** To name the pages to keep instead, use `extract-pages`.

**Input:** One file: .pdf.
**Output:** Edited PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `pages` | `1-3, 8` | **required** | Pages. Page numbers from 1, such as “1-3, 8”. Pages to delete. Use commas for lists and dashes for ranges. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("remove-pages", "report.pdf", { pages: "2, 5-7" });
```

```sh
npx @c0d3h01/tools remove-pages report.pdf --pages '2, 5-7'
```
