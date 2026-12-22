# Hash a file (`hash-file`)

Work out SHA-256, SHA-1, SHA-512, SHA-384, MD5 or CRC32 checksums, compare one with an expected value, or check whether files are identical.

**Limits:** MD5, SHA-1 and CRC32 catch accidents, not tampering.

**Input:** 1 to 50 files of any kind, or the `text` option instead.
**Output:** Checksum list (TXT).

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `expected` | text | none | Compare with. |
| `algorithms` | any of `sha256` SHA-256, `sha1` SHA-1, `sha512` SHA-512, `md5`, `sha384` SHA-384, `crc32` | `sha256` | Algorithms. |
| `text` | text | none | Or hash some text. |

## Example

```js
const result = await runTool("hash-file", "download.iso");
```

```sh
npx @c0d3h01/tools hash-file download.iso
```
