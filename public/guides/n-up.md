# N-up PDF

Place 2, 4, 6, 9 or 16 pages on each sheet. Ideal for handouts, proof sheets and saving paper.

## When to use it

Print slides or proof sheets using less paper.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `perSheet` — Pages per sheet (segment). Choices: 2, 4, 6, 9, 16.
- `paper` — Sheet size (select). Choices: "A4P", "A4L", "LetterP", "LetterL", "LegalP", "A3P", "A3L".
- `margin` — Gutter (number).
- `border` — Draw cell borders (toggle).
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Imposed PDF

## Local execution

Source pages are embedded as vector form XObjects and scaled onto new sheets.

Open [N-up PDF](https://tools.harshalsawant.com/en/tools/n-up/) or call the local MCP tool `n-up`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: impose, multiple pages, handout, 2-up, 4-up, print.
