# Image to PDF (`jpg-to-pdf`)

Put pictures (JPG, PNG, WebP, GIF, TIFF, BMP, AVIF) into one PDF, one per page, in the order given.

**Limits:** For photos of paper that need cleaning up, use `scan-to-pdf`.

**Input:** 1 to 100 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** PDF with one image per page.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `pageSize` | `fit` Fit to image, `a4`, `letter`, `a3` | `fit` | Page size. |
| `orientation` | `auto`, `portrait`, `landscape` | `auto` | Orientation. Only when `pageSize` isn't `fit`. |
| `margin` | 0 to 100 | `0` | Margin. In pt. |
| `dpi` | 48 to 600 | `96` | Source DPI. Sets the page size when “Fit to image” is selected. |

## Example

```js
const result = await runTool("jpg-to-pdf", ["page-1.jpg", "page-2.png"], { pageSize: "a4" });
```

```sh
npx @c0d3h01/tools jpg-to-pdf page-1.jpg page-2.png --page-size a4
```
