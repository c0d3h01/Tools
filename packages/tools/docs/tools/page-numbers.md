# Page numbers (`page-numbers`)

Write page numbers on a PDF, with a choice of format, position, font and first number.

**Input:** One file: .pdf.
**Output:** Numbered PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `format` | `n` 1, `n-of-total` 1 / 12, `page-n` Page 1, `page-n-of-total` Page 1 of 12, `roman` i, ii, iii | `n` | Format. |
| `start` | 1 to 9999 | `1` | Start at. |
| `position` | `tl` Top left, `tc` Top center, `tr` Top right, `l` Middle left, `c` Center, `r` Middle right, `bl` Bottom left, `bc` Bottom center, `br` Bottom right | `bc` | Position. |
| `font` | `Helvetica`, `Times-Roman` Times, `Courier` | `Helvetica` | Font. |
| `fontSize` | 6 to 72 | `11` | Size. In pt. |
| `color` | `#rrggbb` | `#333333` | Colour. A colour such as #1a2b3c. |
| `opacity` | 0.1 to 1 | `1` | Opacity. |
| `margin` | 0 to 200 | `24` | Distance from edge. In pt. |
| `skipFirst` | `true` or `false` | `false` | Skip the first page. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("page-numbers", "report.pdf", { format: "page-n-of-total", skipFirst: true });
```

```sh
npx @c0d3h01/tools page-numbers report.pdf --format page-n-of-total --skip-first
```
