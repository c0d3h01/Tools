# Redact PDF (`redact`)

Permanently remove words, patterns (emails, phone, card and IBAN numbers) or areas from a PDF. Pages with a match become pictures, so nothing is left underneath.

**Limits:** Always check the result: words inside scanned pages aren't found unless `ocr` ran first, and patterns can miss unusual formats.

**Input:** One file: .pdf.
**Output:** Redacted PDF; Redaction report (JSON).

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `terms` | text | none | Words to find and redact. One per line. Each is matched on every page, ignoring case. |
| `patterns` | any of `email` Email addresses, `phone` Phone numbers, `card` Card numbers, `iban` IBANs | none | Also find. |
| `dpi` | `150` 150 dpi, `200` 200 dpi, `300` 300 dpi | `200` | Redacted page resolution. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |
| `areas` | `{ page: number; x: number; y: number; width: number; height: number }[]` | none | Areas to black out. `page` counts from 1. The rest are fractions of the page (0 to 1), measured from its top-left corner as it is displayed. |

## Example

```js
const result = await runTool("redact", "report.pdf", { terms: "Ada Lovelace", patterns: ["email", "phone"] });
```

```sh
npx @c0d3h01/tools redact report.pdf --terms 'Ada Lovelace' --patterns 'email,phone'
```
