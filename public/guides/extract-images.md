# Extract images

Pull every embedded raster image out of a document at its original resolution. JPEGs are saved byte-for-byte.

## When to use it

Recover embedded pictures without rendering entire pages.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `minSize` — Skip images smaller than (number). Ignores icons, bullets and spacer images.
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Images
- ZIP for multiple images

## Local execution

Image objects are read directly from the file; only non-JPEG images are re-encoded, as lossless PNG.

Open [Extract images](https://tools.harshalsawant.com/en/tools/extract-images/) or call the local MCP tool `extract-images`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: photos, pictures, embedded, media, export.
