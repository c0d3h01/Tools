# Watermark

Stamp text or an image across a document with precise position, opacity, rotation and scale. Apply to all pages or a selection.

## When to use it

Mark a draft or internal copy before circulation.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `kind` — Watermark type (segment). Choices: "text", "image".
- `text` — Watermark text (text, required).
- `image` — Watermark image (asset, required). PNG with transparency works best.
- `position` — Position (select). Choices: "tl", "tc", "tr", "l", "c", "r", "bl", "bc", "br".
- `color` — Colour (color).
- `fontSize` — Font size (number).
- `font` — Font (select). Choices: "Helvetica", "Times-Roman", "Courier".
- `opacity` — Opacity (range).
- `rotation` — Rotation (range).
- `scale` — Image width (range). As a share of the page width.
- `tile` — Repeat across the page (toggle).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Watermarked PDF

## Local execution

The mark is drawn into each page's content with real transparency, not a flattened image.

Open [Watermark](https://tools.harshalsawant.com/en/tools/watermark/) or call the local MCP tool `watermark`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: stamp, draft, confidential, logo, brand.
