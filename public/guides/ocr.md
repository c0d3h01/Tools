# OCR PDF

Recognise text on every page and lay an invisible, selectable text layer over the original. Search, copy and ask questions afterwards.

## When to use it

Make a scanned page searchable before copying text or indexing it.

OCR is processor-heavy. Large documents take a while; keep this tab open.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `language` — Document language (select). Choices: "eng", "spa", "fra", "deu", "por", "ita", "nld", "hin", "mar", "jpn", "kor", "chi_sim", "ara", "rus", "tur", "eng+hin", "eng+mar".
- `dpi` — Render quality (select). Choices: 150, 200, 300, 400.
- `skipText` — Skip pages that already have text (toggle).
- `alsoText` — Also export a plain-text file (toggle).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Searchable PDF
- Optional .txt transcript

## Local execution

Tesseract runs as WebAssembly on this device. Language data is served by this site, downloaded once and cached by your browser; no third-party service is involved.

Open [OCR PDF](https://tools.harshalsawant.com/en/tools/ocr/) or call the local MCP tool `ocr`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: scan, searchable, text layer, tesseract, recognize.
