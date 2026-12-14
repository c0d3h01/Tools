# Resize image

Change an image's width and height by percentage or to exact pixels, keeping its proportions unless you say otherwise.

## When to use it

Meet image dimension requirements for a website or application.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–50.

- `mode` — Resize by (segment). Choices: "percent", "pixels".
- `percent` — Size (range). Percent of the original.
- `width` — Width (number).
- `height` — Height (number). 0 keeps the proportions.
- `keepAspect` — Keep proportions (toggle).

## Outputs

- Resized images

## Local execution

Large reductions are drawn in halving steps with high-quality smoothing, which keeps fine detail from turning jagged.

Open [Resize image](https://tools.harshalsawant.com/en/tools/resize-image/) or call the local MCP tool `resize-image`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: scale, dimensions, pixels, width, height, passport, smaller, bigger.
