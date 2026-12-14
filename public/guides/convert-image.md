# Convert image

Turn PNG, WebP, GIF, BMP, TIFF or AVIF into JPG, PNG or WebP. Transparent areas get the background colour you pick when saving as JPG.

## When to use it

Choose a web-friendly format or meet an application’s format requirements.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–50.

- `to` — Convert to (segment). Choices: "jpeg", "png", "webp".
- `quality` — Quality (range).
- `background` — Background for transparent areas (color).

## Outputs

- Converted images

## Local execution

The browser decodes the image, then re-encodes it in the format you chose.

Open [Convert image](https://tools.harshalsawant.com/en/tools/convert-image/) or call the local MCP tool `convert-image`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: jpg to png, png to jpg, webp to jpg, heic, tiff, bmp, format, change.
