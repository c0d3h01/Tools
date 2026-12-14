# Remove photo data

Remove GPS location, camera model, dates, comments and editing history from photos before you share them. The picture itself is not touched.

## When to use it

Strip embedded location and camera details before sharing a photo.

Rotated phone photos keep only their orientation flag so they still show the right way up.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–100.

## Outputs

- Clean images

## Local execution

JPG, PNG and WebP are cleaned losslessly by dropping their metadata blocks; the pixels are copied byte for byte.

Open [Remove photo data](https://tools.harshalsawant.com/en/tools/clean-image/) or call the local MCP tool `clean-image`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: exif, metadata, gps, location, privacy, strip, remove.
