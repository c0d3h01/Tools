# Remove photo data (`clean-image`)

Remove location, camera details and dates from pictures without changing how they look.

**Limits:** It doesn't hide anything visible in the picture.

**Input:** 1 to 100 files: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** Clean images.

## Options

None.

## Example

```js
const result = await runTool("clean-image", "photo.jpg");
```

```sh
npx @c0d3h01/tools clean-image photo.jpg
```
