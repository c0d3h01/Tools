# Compress image (`compress-image`)

Make pictures smaller by quality, largest side or a target size in KB. Location and camera details are dropped too.

**Limits:** To set an exact width or height, use `resize-image`.

**Input:** 1 to 50 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Compressed images; ZIP when there are several.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `quality` | 0.3 to 0.95 | `0.75` | Quality. |
| `maxSide` | `keep` Keep size, `4k` 3840 px (4K), `2k` 2560 px, `hd` 1920 px (HD), `web` 1280 px (web), `small` 800 px (small) | `keep` | Largest side. |
| `format` | `auto` Same as original, `jpeg` JPG, `webp` WebP (smallest), `png` | `auto` | Save as. |
| `targetKB` | 0 to 20000 | `0` | Target size. In KB. 0 means no target. With a target, quality is found for you and the image shrinks only if it has to. |

## Example

```js
const result = await runTool("compress-image", "photo.jpg", { targetKB: 200 });
```

```sh
npx @c0d3h01/tools compress-image photo.jpg --target-k-b 200
```
