# Make a ZIP (`zip-files`)

Put files into one ZIP archive.

**Limits:** It can't add a password. Folders aren't kept.

**Input:** 1 to 500 files of any kind.
**Output:** ZIP.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `name` | text | none | ZIP name. |
| `level` | `store` None, `normal`, `max` Smallest | `normal` | Compression. |

## Example

```js
const result = await runTool("zip-files", ["report.pdf", "photo.jpg"], { name: "for-ada" });
```

```sh
npx @c0d3h01/tools zip-files report.pdf photo.jpg --name for-ada
```
