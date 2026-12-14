# Make favicon

Turn a logo or photo into favicon.ico (16, 32 and 48 px), an Apple touch icon, Android icons, a web manifest and the HTML tags to paste into your page.

## When to use it

Create a set of browser and mobile icons from a logo.

## Inputs

Files: .jpg,.jpeg,.png,.webp,.gif,.tif,.tiff,.bmp,.avif,image/*. Count: 1–1.

- `fit` — Shape (segment). Choices: "contain", "cover".
- `padding` — Space around (%) (range).
- `background` — Background (segment). Choices: "transparent", "white", "color".
- `color` — Background colour (color).

## Outputs

- favicon.ico
- PNG icons
- site.webmanifest
- ZIP

## Local execution

The picture is drawn once at 1024 px, then scaled down in halving steps so small sizes stay crisp. The .ico holds PNG images.

Open [Make favicon](https://tools.harshalsawant.com/en/tools/make-favicon/) or call the local MCP tool `make-favicon`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: favicon, ico, website icon, apple touch icon, pwa, manifest, logo, app icon.
