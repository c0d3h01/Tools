# Compress image

Shrink JPG, PNG and WebP files for email, forms and websites. Set a quality, cap the size in pixels, or ask for an exact file size such as under 200 KB.

## When to use it

Prepare photos for an upload with a strict file size limit.

WebP is usually a third smaller than JPG at the same look.

Location and camera details are dropped along the way.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–50.

- `quality` — Quality (range).
- `maxSide` — Largest side (select). Choices: "keep", "4k", "2k", "hd", "web", "small".
- `format` — Save as (select). Choices: "auto", "jpeg", "webp", "png".
- `targetKB` — Target size (number). 0 means no target. With a target, quality is found for you and the image shrinks only if it has to.

## Outputs

- Compressed images
- ZIP when there are several

## Local execution

Each image is redrawn in a background thread and re-encoded; a target size is met by searching for the highest quality that fits.

Open [Compress image](https://tools.harshalsawant.com/en/tools/compress-image/) or call the local MCP tool `compress-image`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: reduce, shrink, smaller, optimize, jpg, png, webp, kb, photo, upload limit.
