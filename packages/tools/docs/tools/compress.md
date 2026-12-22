# Compress PDF (`compress`)

Make a PDF smaller by recompressing and downsampling its pictures. Text and line art stay sharp.

**Limits:** A PDF that is mostly text shrinks little. For picture files, use `compress-image`.

**Input:** One file: .pdf.
**Output:** Compressed PDF; Before/after size report.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `level` | `light`, `balanced`, `high` Strong (110 dpi · ebook), `extreme` | `balanced` | Compression level. Stronger levels soften photographs. Text and vector graphics keep full quality. |
| `grayscale` | `true` or `false` | `false` | Convert images to greyscale. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("compress", "report.pdf", { level: "high" });
```

```sh
npx @c0d3h01/tools compress report.pdf --level high
```
