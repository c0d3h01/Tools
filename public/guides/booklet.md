# PDF Booklet

Impose pages in booklet order so a stack of sheets folds into a zine, programme or small book. Long-edge and short-edge duplex supported.

## When to use it

Arrange pages in the order needed for a folded booklet.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `binding` — Duplex flip (segment). Choices: "long", "short". Match your printer's duplex setting. Short edge turns every back side upside down.
- `paper` — Sheet size (select). Choices: "A4L", "LetterL", "A3L".
- `margin` — Gutter (number).
- `guides` — Add fold guides (toggle).
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Booklet-imposed PDF

## Local execution

Pages are padded to a multiple of four and placed two per side in saddle-stitch order.

Open [PDF Booklet](https://tools.harshalsawant.com/en/tools/booklet/) or call the local MCP tool `booklet`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: impose, zine, fold, saddle stitch, print.
