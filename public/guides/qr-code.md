# Make a QR code

Turn a link, Wi-Fi details, contact or any text into a QR code. Download a PNG for documents and an SVG that stays sharp at any size.

## When to use it

Put a scannable link or short note on printed material.

For Wi-Fi, type WIFI:S:NetworkName;T:WPA;P:password;; and phones offer to join the network.

## Inputs

Text input only.

- `text` — Text or link (textarea, required).
- `size` — PNG size (segment). Choices: 512, 1024, 2048.
- `ecc` — Error correction (select). Choices: "L", "M", "Q", "H".
- `foreground` — Code colour (color).
- `background` — Background (color).
- `margin` — Quiet zone (number). The blank border scanners need. Keep 4 unless the code sits on a plain background.

## Outputs

- PNG
- SVG

## Local execution

The code is generated in a background thread with no tracking and no redirect: it holds exactly what you type.

Open [Make a QR code](https://tools.harshalsawant.com/en/tools/qr-code/) or call the local MCP tool `qr-code`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: qr, qr code, barcode, link, url, wifi, scan, menu, generator.
