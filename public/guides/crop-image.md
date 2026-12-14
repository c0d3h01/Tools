# Crop image

Crop to a standard shape such as square, 4:5 or 16:9, or trim the plain border around a scan or screenshot automatically.

## When to use it

Frame a profile photo or remove unwanted edges.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–50.

- `mode` — Crop (segment). Choices: "ratio", "trim".
- `ratio` — Shape (cards). Choices: "1:1", "4:5", "3:2", "4:3", "16:9", "9:16".
- `anchor` — Keep (select). Choices: "center", "top", "bottom", "left", "right".
- `tolerance` — Tolerance (range). Higher trims shadows and soft edges too.
- `padding` — Padding (number).

## Outputs

- Cropped images

## Local execution

Trim finds the border colour from the corners and keeps the smallest box that holds everything else.

Open [Crop image](https://tools.harshalsawant.com/en/tools/crop-image/) or call the local MCP tool `crop-image`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: square, aspect ratio, trim, border, instagram, profile, cut.
