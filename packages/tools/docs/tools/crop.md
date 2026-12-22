# Crop PDF (`crop`)

Trim the edges of PDF pages by a percentage of the page size.

**Limits:** Cropped content is hidden, not deleted. To remove private content, use `redact`. For picture files, use `crop-image`.

**Input:** One file: .pdf.
**Output:** Cropped PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `top` | 0 to 98 | `5` | Top. In percent. |
| `bottom` | 0 to 98 | `5` | Bottom. In percent. |
| `left` | 0 to 98 | `5` | Left. In percent. |
| `right` | 0 to 98 | `5` | Right. In percent. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("crop", "report.pdf", { top: 10, bottom: 10, left: 5, right: 5 });
```

```sh
npx @c0d3h01/tools crop report.pdf --top 10 --bottom 10 --left 5 --right 5
```
