# Unlock PDF (`unlock`)

Remove the encryption from a PDF whose password you have, or one that opens without a password but limits what readers may do.

**Limits:** It can't recover or guess a password.

**Input:** One file: .pdf.
**Output:** Unlocked PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("unlock", "report.pdf", { password: "its password" });
```

```sh
npx @c0d3h01/tools unlock report.pdf --password 'its password'
```
