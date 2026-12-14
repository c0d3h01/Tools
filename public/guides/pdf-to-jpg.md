# PDF to image

Export pages as JPG, PNG or WebP at up to 400 dpi. One page returns a single image; several pages return a ZIP.

## When to use it

Embed a page in a presentation or share it as an image.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `format` — Format (segment). Choices: "jpg", "png", "webp".
- `dpi` — Resolution (select). Choices: 72, 150, 300, 400.
- `quality` — Quality (range).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Images
- ZIP for multiple pages

## Local execution

Pages are rendered with pdf.js and encoded by your browser.

Open [PDF to image](https://tools.harshalsawant.com/en/tools/pdf-to-jpg/) or call the local MCP tool `pdf-to-jpg`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: jpg, jpeg, png, webp, image, export, render.
