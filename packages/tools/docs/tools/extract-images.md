# Extract images (`extract-images`)

Save the pictures embedded in a PDF at their original resolution.

**Limits:** To turn whole pages into pictures, use `pdf-to-jpg`.

**Input:** One file: .pdf.
**Output:** Images; ZIP for multiple images.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `minSize` | 0 to 1000 | `32` | Skip images smaller than. In px. Ignores icons, bullets and spacer images. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("extract-images", "report.pdf");
```

```sh
npx @c0d3h01/tools extract-images report.pdf
```
