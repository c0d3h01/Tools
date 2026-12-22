# Resize image (`resize-image`)

Change the size of pictures by percentage or to exact pixels.

**Limits:** To cut part of a picture away, use `crop-image`.

**Input:** 1 to 50 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Resized images.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `mode` | `percent` Percentage, `pixels` | `percent` | Resize by. |
| `percent` | 5 to 200 | `50` | Size. Percent of the original. Only when `mode` is `percent`. |
| `width` | 0 to 16000 | `0` | Width. In px. 0 keeps the proportions. Only when `mode` is `pixels`. |
| `height` | 0 to 16000 | `0` | Height. In px. 0 keeps the proportions. Only when `mode` is `pixels`. |
| `keepAspect` | `true` or `false` | `true` | Keep proportions. Only when `mode` is `pixels`. |

## Example

```js
const result = await runTool("resize-image", "photo.jpg", { mode: "pixels", width: 1200 });
```

```sh
npx @c0d3h01/tools resize-image photo.jpg --mode pixels --width 1200
```
