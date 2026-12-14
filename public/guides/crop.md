# Crop PDF

Cut equal margins from every edge, or open the visual cropper to draw an exact region. Text is never re-rendered.

## When to use it

Reduce excess margins for reading or printing. Cropping does not redact hidden content.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `top` — Top (number).
- `bottom` — Bottom (number).
- `left` — Left (number).
- `right` — Right (number).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Cropped PDF

## Local execution

It sets each page's crop box; content outside it is hidden, not deleted. Use Redact to remove content for good.

Open [Crop PDF](https://tools.harshalsawant.com/en/tools/crop/) or call the local MCP tool `crop`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: trim, margins, cut, white space.
