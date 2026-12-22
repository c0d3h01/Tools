# Make favicon (`make-favicon`)

Make a website's icon files from one picture: favicon.ico, PNG icons, a web manifest and the HTML tags.

**Limits:** Start from a square picture of at least 512 pixels.

**Input:** One file: .jpg, .jpeg, .png, .webp, .gif, .tif, .tiff, .bmp, .avif.
**Output:** favicon.ico; PNG icons; site.webmanifest; ZIP.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `fit` | `contain` Fit whole picture, `cover` Fill the square | `contain` | Shape. |
| `padding` | 0 to 30 | `0` | Space around (%). |
| `background` | `transparent` None, `white`, `color` Colour | `transparent` | Background. |
| `color` | `#rrggbb` | `#111111` | Background colour. A colour such as #1a2b3c. Only when `background` is `color`. |

## Example

```js
const result = await runTool("make-favicon", "logo.png");
```

```sh
npx @c0d3h01/tools make-favicon logo.png
```
