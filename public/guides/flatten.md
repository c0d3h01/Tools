# Flatten PDF

Bake form fields and annotations into the page, or rasterise every page so nothing can shift on another machine.

## When to use it

Preserve how a completed form looks across viewers.

Image mode makes text unsearchable. Keep the original.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `mode` — Flatten (segment). Choices: "forms", "raster".
- `dpi` — Resolution (select). Choices: 150, 200, 300.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Flattened PDF

## Local execution

Form mode keeps vector text; image mode renders each page with pdf.js at the resolution you choose.

Open [Flatten PDF](https://tools.harshalsawant.com/en/tools/flatten/) or call the local MCP tool `flatten`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: rasterize, freeze, annotations, forms, print.
