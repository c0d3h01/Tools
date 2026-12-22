# Rotate image (`rotate-image`)

Turn pictures by 90, 180 or 270 degrees clockwise, or mirror them.

**Limits:** For PDF pages, use `rotate`.

**Input:** 1 to 50 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Rotated images.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `angle` | `0` None, `90` 90° right, `180` 180°, `270` 90° left | `90` | Turn. |
| `flipH` | `true` or `false` | `false` | Mirror across. |
| `flipV` | `true` or `false` | `false` | Mirror up and down. |

## Example

```js
const result = await runTool("rotate-image", "photo.jpg", { angle: 90 });
```

```sh
npx @c0d3h01/tools rotate-image photo.jpg --angle 90
```
