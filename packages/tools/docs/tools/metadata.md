# Edit metadata (`metadata`)

Set a PDF's title, author, subject, creator and keywords, or clear them all with `strip`. Anything left out stays as it is.

**Limits:** It doesn't touch what is written on the pages.

**Input:** One file: .pdf.
**Output:** PDF with updated metadata; Before/after summary.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `title` | text | none | Title. |
| `author` | text | none | Author. |
| `subject` | text | none | Subject. |
| `creator` | text | none | Creator. |
| `keywords` | text | none | Keywords. Comma-separated. |
| `strip` | `true` or `false` | `false` | Remove all metadata instead. Clears every field, dates and producer included. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("metadata", "report.pdf", { title: "Annual report" });
```

```sh
npx @c0d3h01/tools metadata report.pdf --title 'Annual report'
```
