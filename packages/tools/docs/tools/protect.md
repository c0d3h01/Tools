# Protect PDF (`protect`)

Encrypt a PDF with a password (AES-256) and choose what readers may do.

**Limits:** Permissions such as no printing depend on the reader's software. Only the open password keeps people out.

**Input:** One file: .pdf.
**Output:** Encrypted PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `userPassword` | text | **required** | Open password. Share this with the people who should read it. |
| `ownerPassword` | text | none | Owner password. Leave empty to generate a strong one automatically. |
| `permissions` | any of `printing` Print, `copying` Copy text and images, `modifying` Modify content, `annotating` Annotate, `fillingForms` Fill forms, `documentAssembly` Assemble pages, `contentAccessibility` Screen readers | `printing`, `copying`, `contentAccessibility` | Allow readers to. |

## Example

```js
const result = await runTool("protect", "report.pdf", { userPassword: "a long password" });
```

```sh
npx @c0d3h01/tools protect report.pdf --user-password 'a long password'
```
