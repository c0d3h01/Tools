# Make a QR code (`qr-code`)

Make a QR code as PNG and SVG from a link or any text.

**Limits:** It makes codes; it doesn't read them.

**Input:** None.
**Output:** PNG; SVG.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `text` | text | **required** | Text or link. |
| `size` | `512` 512 px, `1024` 1024 px, `2048` 2048 px | `1024` | PNG size. |
| `ecc` | `L` Low (smallest), `M` Medium, `Q` High, `H` Highest (for logos or print) | `M` | Error correction. |
| `foreground` | `#rrggbb` | `#000000` | Code colour. A colour such as #1a2b3c. |
| `background` | `#rrggbb` | `#ffffff` | Background. A colour such as #1a2b3c. |
| `margin` | 0 to 8 | `4` | Quiet zone. In modules. The blank border scanners need. Keep 4 unless the code sits on a plain background. |

## Example

```js
const result = await runTool("qr-code", [], { text: "https://example.com" });
```

```sh
npx @c0d3h01/tools qr-code --text https://example.com
```
