# JSON to CSV (`json-to-csv`)

Turn a JSON array of records into CSV. Nested fields become columns such as `address.city`.

**Input:** One file: .json, .txt, or the `text` option instead.
**Output:** CSV.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `text` | text | none | Or paste JSON. |
| `delimiter` | `,` Comma, `;` Semicolon, `tab` | `,` | Separator. |
| `bom` | `true` or `false` | `true` | Excel-friendly accents. Adds a byte-order mark so Excel reads é, ü and non-Latin text correctly. |

## Example

```js
const result = await runTool("json-to-csv", "records.json");
```

```sh
npx @c0d3h01/tools json-to-csv records.json
```
