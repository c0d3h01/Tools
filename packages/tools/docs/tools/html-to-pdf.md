# HTML to PDF (`html-to-pdf`)

Convert an HTML file to a PDF: headings, text, lists, tables and embedded pictures.

**Limits:** It doesn't run a browser: CSS layout, scripts, web fonts and linked pictures are ignored, and it can't open a web address.

**Input:** One file: .html, .htm.
**Output:** PDF snapshot.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `paper` | `a4`, `letter`, `a3`, `a5` | `a4` | Paper. |
| `margin` | 0 to 50 | `12` | Margin. In mm. |
| `scale` | 0.5 to 2 | `1` | Scale. |
| `landscape` | `true` or `false` | `false` | Landscape. |
| `background` | `true` or `false` | `true` | Print backgrounds. |

## Example

```js
const result = await runTool("html-to-pdf", "invoice.html", { paper: "a4" });
```

```sh
npx @c0d3h01/tools html-to-pdf invoice.html --paper a4
```
