# Merge PDF (`merge`)

Join 2 to 50 PDFs into one, in the order given, with a bookmark for each source.

**Limits:** It takes PDFs only. Turn pictures into a PDF with `jpg-to-pdf` first.

**Input:** 2 to 50 files: .pdf.
**Output:** One merged PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `addBookmarks` | `true` or `false` | `true` | Add file bookmarks. Create a navigable bookmark for each source document. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("merge", ["cover.pdf", "report.pdf"]);
```

```sh
npx @c0d3h01/tools merge cover.pdf report.pdf
```
