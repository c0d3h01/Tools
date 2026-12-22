# Crop image (`crop-image`)

Cut pictures to a shape such as 1:1 or 16:9 (`ratio`), trim a plain border (`trim`), or cut to exact pixels (`area`).

**Limits:** To change the size without cutting anything off, use `resize-image`.

**Input:** 1 to 50 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Cropped images.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `mode` | `area` By hand, `ratio` All to a shape, `trim` Trim borders | **required** | Crop. |
| `ratio` | `1:1`, `4:5`, `3:2`, `4:3`, `16:9`, `9:16` | `1:1` | Shape. Only when `mode` is `ratio`. |
| `anchor` | `center` Middle, `top`, `bottom`, `left`, `right` | `center` | Keep. Only when `mode` is `ratio`. |
| `tolerance` | 0 to 80 | `16` | Tolerance. Higher trims shadows and soft edges too. Only when `mode` is `trim`. |
| `padding` | 0 to 400 | `0` | Padding. In px. Only when `mode` is `trim`. |
| `areas` | `{ x: number; y: number; width: number; height: number }[]` | none | For `area` mode: the part of each picture to keep, in pixels from its top-left corner. One for each file, in the same order. |

## Example

```js
const result = await runTool("crop-image", "photo.jpg", { mode: "ratio", ratio: "16:9" });
```

```sh
npx @c0d3h01/tools crop-image photo.jpg --mode ratio --ratio 16:9
```
