# Watermark (`watermark`)

Stamp text or a picture on PDF pages, once or tiled. Also useful for placing a logo.

**Limits:** A watermark can be removed by someone with PDF software. It doesn't protect or hide anything.

**Input:** One file: .pdf.
**Output:** Watermarked PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `kind` | `text`, `image` | `text` | Watermark type. |
| `text` | text | none | Watermark text. Needed when `kind` is `text`. |
| `image` | a picture file | none | Watermark image. Path of a picture file. PNG with transparency works best. Needed when `kind` is `image`. |
| `position` | `tl` Top left, `tc` Top center, `tr` Top right, `l` Middle left, `c` Center, `r` Middle right, `bl` Bottom left, `bc` Bottom center, `br` Bottom right | `c` | Position. |
| `color` | `#rrggbb` | `#ff5c35` | Colour. A colour such as #1a2b3c. Only when `kind` is `text`. |
| `fontSize` | 8 to 200 | `56` | Font size. In pt. Only when `kind` is `text`. |
| `font` | `Helvetica`, `Times-Roman` Times, `Courier` | `Helvetica` | Font. Only when `kind` is `text`. |
| `opacity` | 0.05 to 1 | `0.25` | Opacity. |
| `rotation` | -180 to 180 | `45` | Rotation. |
| `scale` | 0.05 to 1 | `0.4` | Image width. As a share of the page width. Only when `kind` is `image`. |
| `tile` | `true` or `false` | `false` | Repeat across the page. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("watermark", "report.pdf", { text: "DRAFT", opacity: 0.2 });
```

```sh
npx @c0d3h01/tools watermark report.pdf --text DRAFT --opacity 0.2
```
