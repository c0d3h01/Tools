# Rotate PDF

Rotate every page or just the ones that need it. Choose 90, 180 or 270 degrees clockwise.

## When to use it

Correct a sideways or upside-down page without rotating the rest.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `angle` — Rotation (segment). Choices: 90, 180, 270.
- `pages` — Pages (pages). Which pages should turn? Leave empty for all.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Rotated PDF

## Local execution

Only the page's /Rotate entry changes, so rotation is lossless and instant.

Open [Rotate PDF](https://tools.harshalsawant.com/en/tools/rotate/) or call the local MCP tool `rotate`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: turn, orientation, landscape, portrait, sideways.
