# Scan to PDF

Convert photographed pages to a tidy PDF, with greyscale, contrast and white-point correction to make text stand out.

## When to use it

Improve the legibility of photographed pages before sharing them.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–100.

- `grayscale` — Convert to greyscale (toggle).
- `contrast` — Contrast (range).
- `whiten` — Whiten paper (toggle). Stretch levels so the page background becomes white.
- `pageSize` — Page size (select). Choices: "fit", "a4", "letter", "a3".
- `orientation` — Orientation (select). Choices: "auto", "portrait", "landscape".
- `margin` — Margin (number).

## Outputs

- Cleaned scan PDF

## Local execution

Pixels are adjusted with an OffscreenCanvas in a background thread, then compressed as JPEG.

Open [Scan to PDF](https://tools.harshalsawant.com/en/tools/scan-to-pdf/) or call the local MCP tool `scan-to-pdf`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: camera, phone, document scanner, photo, grayscale.
