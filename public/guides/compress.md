# Compress PDF

Recompress photographs, downsample oversized images and pack objects into compressed streams. Pick a level for where the file is going.

## When to use it

Fit a PDF within an attachment or submission size limit.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `level` — Compression level (cards). Choices: "light", "balanced", "high", "extreme". Stronger levels soften photographs. Text and vector graphics keep full quality.
- `grayscale` — Convert images to greyscale (toggle).
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Compressed PDF
- Before/after size report

## Local execution

Images are decoded and re-encoded with your browser's codecs; vector text and line art are never touched.

Open [Compress PDF](https://tools.harshalsawant.com/en/tools/compress/) or call the local MCP tool `compress`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: shrink, reduce size, optimize, email, smaller.
