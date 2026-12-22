# CSV to JSON (`csv-to-json`)

Turn CSV or TSV into a JSON array of records.

**Limits:** It doesn't read .xlsx.

**Input:** One file: .csv, .tsv, .txt, or the `text` option instead.
**Output:** JSON.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `text` | text | none | Or paste CSV. |
| `header` | `true` or `false` | `true` | First row holds the column names. |
| `types` | `true` or `false` | `true` | Turn numbers and true/false into values. |
| `delimiter` | `auto` Detect, `,` Comma, `;` Semicolon, `tab`, `\|` Pipe | `auto` | Separator. |

## Example

```js
const result = await runTool("csv-to-json", "data.csv");
```

```sh
npx @c0d3h01/tools csv-to-json data.csv
```
