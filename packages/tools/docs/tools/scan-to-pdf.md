# Scan to PDF (`scan-to-pdf`)

Turn photos of paper into a clean PDF: greyscale, more contrast and a white background.

**Limits:** It doesn't read the text: run `ocr` on the result. To keep pictures as they are, use `jpg-to-pdf`.

**Input:** 1 to 100 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Cleaned scan PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `grayscale` | `true` or `false` | `true` | Convert to greyscale. |
| `contrast` | 0.5 to 2.5 | `1.2` | Contrast. |
| `whiten` | `true` or `false` | `true` | Whiten paper. Stretch levels so the page background becomes white. |
| `pageSize` | `fit` Fit to image, `a4`, `letter`, `a3` | `a4` | Page size. |
| `orientation` | `auto`, `portrait`, `landscape` | `auto` | Orientation. |
| `margin` | 0 to 100 | `0` | Margin. In pt. |

## Example

```js
const result = await runTool("scan-to-pdf", "receipt.jpg");
```

```sh
npx @c0d3h01/tools scan-to-pdf receipt.jpg
```
