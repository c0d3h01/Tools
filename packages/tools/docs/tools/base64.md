# Base64 encode or decode (`base64`)

Turn a file or text into Base64, or Base64 back into the original file.

**Input:** One file of any kind, or the `text` option instead.
**Output:** Text file, or the decoded file.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `mode` | `encode`, `decode` | `encode` | Direction. |
| `text` | text | none | Or paste text. |
| `dataUri` | `true` or `false` | `false` | Make a data: URI. For embedding a picture or font straight into HTML or CSS. Only when `mode` is `encode`. |
| `wrap` | `true` or `false` | `false` | Break lines at 76 characters. The MIME email style. Only when `mode` is `encode`. |

## Example

```js
const result = await runTool("base64", "logo.png", { dataUri: true });
```

```sh
npx @c0d3h01/tools base64 logo.png --data-uri
```
