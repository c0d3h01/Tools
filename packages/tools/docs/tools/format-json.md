# Format JSON (`format-json`)

Check that JSON is valid, find where it breaks, and indent or minify it.

**Input:** One file: .json, .geojson, .txt, or the `text` option instead.
**Output:** JSON.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `text` | text | none | Or paste JSON. |
| `mode` | `pretty` Readable, `minify` Minified | `pretty` | Output. |
| `indent` | `2` 2 spaces, `4` 4 spaces, `tab` Tabs | `2` | Indent. Only when `mode` is `pretty`. |
| `sortKeys` | `true` or `false` | `false` | Sort keys A to Z. |

## Example

```js
const result = await runTool("format-json", "data.json", { sortKeys: true });
```

```sh
npx @c0d3h01/tools format-json data.json --sort-keys
```
