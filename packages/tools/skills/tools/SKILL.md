---
name: tools
description: Work with PDF, image, Office, ZIP, JSON and CSV files on this machine without uploading them. Use to merge, split, reorder, rotate, compress, convert, OCR, redact, watermark, protect, unlock or compare PDFs, read a PDF as text or Markdown, fill PDF forms, resize, crop, convert or clean photos, make favicons and QR codes, or check file hashes.
---

# Tools

Everything goes through one command, and runs locally. It needs Node 22 or later.

```sh
npx -y @c0d3h01/tools find "make a pdf smaller"      # which tool fits
npx -y @c0d3h01/tools help compress                  # its options
npx -y @c0d3h01/tools compress report.pdf --level high -o out --json
```

1. If you aren't sure which tool fits, run `find`, or `guide` for the full table with limits and common jobs.
2. Run `help <tool>` before using a tool for the first time. Don't guess options: unknown ones are refused.
3. Run it with `--json` and read `files` for the paths, or `error.message` for what to change.
4. Look at the result before reporting it, above all after `redact`, `ocr` and `pdf-to-excel`.

Inputs are never changed, and an existing file is only replaced when `--force` is given. Pages count from 1. Pass passwords with `--options <file.json>`, not on the command line, and delete that file afterwards.

If a PDF gives no text, it is a scan: run `ocr` first. There is no tool for signing, for editing the text of a PDF, or for turning a web address into a PDF.
