# PDF to image (`pdf-to-jpg`)

Draw PDF pages as JPG, PNG or WebP pictures, one per page.

**Limits:** To get the original pictures inside a PDF, use `extract-images`.

**Input:** One file: .pdf.
**Output:** Images; ZIP for multiple pages.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `format` | `jpg`, `png`, `webp` | `jpg` | Format. |
| `dpi` | `72` 72 dpi · screen, `150` 150 dpi · balanced, `300` 300 dpi · print, `400` 400 dpi · maximum | `150` | Resolution. |
| `quality` | 0.4 to 1 | `0.88` | Quality. Only when `format` isn't `png`. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdf-to-jpg", "report.pdf", { format: "png", dpi: 150, pages: "1" });
```

```sh
npx @c0d3h01/tools pdf-to-jpg report.pdf --format png --dpi 150 --pages 1
```
