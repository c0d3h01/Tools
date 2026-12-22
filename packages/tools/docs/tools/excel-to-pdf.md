# Excel to PDF (`excel-to-pdf`)

Lay out an .xlsx or .csv file as PDF tables, with a section for each sheet.

**Limits:** It prints cell values, not charts. It can't read .xls.

**Input:** One file: .xlsx, .csv.
**Output:** PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `paper` | `a4`, `letter`, `legal`, `a3`, `a5` | `a4` | Paper. |
| `landscape` | `true` or `false` | `true` | Landscape. |
| `gridlines` | `true` or `false` | `true` | Print gridlines. |

## Example

```js
const result = await runTool("excel-to-pdf", "figures.xlsx");
```

```sh
npx @c0d3h01/tools excel-to-pdf figures.xlsx
```
