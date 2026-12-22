# Convert image (`convert-image`)

Convert pictures (JPG, PNG, WebP, GIF, BMP, TIFF, AVIF) to JPG, PNG or WebP.

**Limits:** Animated GIFs keep only one frame. It can't read HEIC or SVG. To put pictures in a PDF, use `jpg-to-pdf`.

**Input:** 1 to 50 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Converted images.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `to` | `jpeg` JPG, `png`, `webp` | `jpeg` | Convert to. |
| `quality` | 0.3 to 1 | `0.9` | Quality. Only when `to` isn't `png`. |
| `background` | `#rrggbb` | `#ffffff` | Background for transparent areas. A colour such as #1a2b3c. Only when `to` is `jpeg`. |

## Example

```js
const result = await runTool("convert-image", "photo.png", { to: "webp" });
```

```sh
npx @c0d3h01/tools convert-image photo.png --to webp
```
