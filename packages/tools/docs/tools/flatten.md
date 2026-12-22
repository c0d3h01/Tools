# Flatten PDF (`flatten`)

Bake form fields and annotations into the page so they can't be edited. `raster` mode turns every page into a picture.

**Limits:** `raster` mode makes text unsearchable. To hide private content, use `redact`.

**Input:** One file: .pdf.
**Output:** Flattened PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `mode` | `forms` Forms & annotations, `raster` Whole pages to images | `forms` | Flatten. |
| `dpi` | `150` 150 dpi · screen, `200` 200 dpi · balanced, `300` 300 dpi · print | `200` | Resolution. Only when `mode` is `raster`. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("flatten", "report.pdf", { mode: "forms" });
```

```sh
npx @c0d3h01/tools flatten report.pdf --mode forms
```
