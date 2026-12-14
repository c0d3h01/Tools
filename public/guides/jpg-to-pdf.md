# Image to PDF

Combine JPG, PNG, WebP, GIF, TIFF, AVIF or BMP files into a PDF. Each image becomes a page, centred and scaled without distortion.

## When to use it

Collect pictures of receipts or handwritten notes in one PDF.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–100.

- `pageSize` — Page size (select). Choices: "fit", "a4", "letter", "a3".
- `orientation` — Orientation (select). Choices: "auto", "portrait", "landscape".
- `margin` — Margin (number).
- `dpi` — Source DPI (number). Sets the page size when “Fit to image” is selected.

## Outputs

- PDF with one image per page

## Local execution

JPEG and PNG are embedded without re-encoding; phone photos are turned the right way up from their EXIF orientation.

Open [Image to PDF](https://tools.harshalsawant.com/en/tools/jpg-to-pdf/) or call the local MCP tool `jpg-to-pdf`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: jpg, jpeg, png, photo, picture, image, heic.
