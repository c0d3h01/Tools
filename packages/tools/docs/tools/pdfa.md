# PDF to PDF/A (`pdfa`)

Convert a PDF towards PDF/A for long-term archiving. `rasterize` always gives a self-contained file, but its pages become pictures.

**Limits:** Check the result with a PDF/A validator where conformance is a legal requirement.

**Input:** One file: .pdf.
**Output:** PDF/A document; Font report.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `conformance` | `1B` PDF/A-1b, `2B` PDF/A-2b, `3B` PDF/A-3b | `2B` | Conformance. |
| `mode` | `auto` Rasterise only if needed, `preserve` Keep text, report the problem, `rasterize` Always rasterise | `auto` | When fonts are not embedded. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("pdfa", "report.pdf", { conformance: "2B" });
```

```sh
npx @c0d3h01/tools pdfa report.pdf --conformance 2B
```
