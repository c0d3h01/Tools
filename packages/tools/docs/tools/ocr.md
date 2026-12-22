# OCR PDF (`ocr`)

Read the text in a scanned PDF and add an invisible, searchable text layer. Set `alsoText` to get a .txt file too.

**Limits:** It is slow, at seconds per page. If the PDF already has selectable text, use `pdf-to-text`. It takes PDFs only: turn a picture into one with `jpg-to-pdf` first.

**Input:** One file: .pdf.
**Output:** Searchable PDF; Optional .txt transcript.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `language` | `eng` English, `spa` Spanish, `fra` French, `deu` German, `por` Portuguese, `ita` Italian, `nld` Dutch, `hin` Hindi, `mar` Marathi, `jpn` Japanese, `kor` Korean, `chi_sim` Chinese (Simplified), `ara` Arabic, `rus` Russian, `tur` Turkish, `eng+hin` English + Hindi, `eng+mar` English + Marathi | `eng` | Document language. |
| `dpi` | `150` 150 dpi · fast, `200` 200 dpi, `300` 300 dpi · recommended, `400` 400 dpi · small print | `300` | Render quality. |
| `skipText` | `true` or `false` | `true` | Skip pages that already have text. |
| `alsoText` | `true` or `false` | `false` | Also export a plain-text file. |
| `pages` | `1-3, 8` | all pages | Pages. Page numbers from 1, such as “1-3, 8”. All pages unless you narrow the range. |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |

## Example

```js
const result = await runTool("ocr", "report.pdf", { language: "eng", alsoText: true });
```

```sh
npx @c0d3h01/tools ocr report.pdf --language eng --also-text
```
