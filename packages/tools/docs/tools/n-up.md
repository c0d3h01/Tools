# N-up PDF (`n-up`)

Put 2, 4, 6, 9 or 16 pages on each sheet, for handouts or saving paper.

**Limits:** For a folded booklet, use `booklet`.

**Input:** One file: .pdf.
**Output:** Imposed PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `perSheet` | `2` 2-up, `4` 4-up, `6` 6-up, `9` 9-up, `16` 16-up | `2` | Pages per sheet. |
| `paper` | `A4P` A4 portrait, `A4L` A4 landscape, `LetterP` Letter portrait, `LetterL` Letter landscape, `LegalP` Legal portrait, `A3P` A3 portrait, `A3L` A3 landscape | `A4P` | Sheet size. |
| `margin` | 0 to 40 | `10` | Gutter. In pt. |
| `border` | `true` or `false` | `false` | Draw cell borders. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("n-up", "report.pdf", { perSheet: 4 });
```

```sh
npx @c0d3h01/tools n-up report.pdf --per-sheet 4
```
