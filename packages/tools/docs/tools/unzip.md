# Open a ZIP (`unzip`)

Get the files out of a ZIP archive.

**Limits:** Folders are flattened. It can't open password-protected archives, or .rar and .7z.

**Input:** One file: .zip.
**Output:** Files from the ZIP.

## Options

None.

## Example

```js
const result = await runTool("unzip", "archive.zip");
```

```sh
tools unzip archive.zip
```
