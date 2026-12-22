# Rotate PDF (`rotate`)

Turn all or some pages of a PDF by 90, 180 or 270 degrees clockwise. Lossless.

**Limits:** For picture files, use `rotate-image`.

**Input:** One file: .pdf.
**Output:** Rotated PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `angle` | `90` 90° right, `180` 180°, `270` 90° left | `90` | Rotation. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. Which pages should turn? Leave empty for all. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("rotate", "report.pdf", { angle: 90, pages: "2" });
```

```sh
npx @c0d3h01/tools rotate report.pdf --angle 90 --pages 2
```
