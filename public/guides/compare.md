# Compare PDF

Place two versions side by side. It highlights changed pixels on every page and lists added and removed text with page numbers.

## When to use it

Check a revised contract or proof for visible changes.

Add the older version first, then the newer one.

## Inputs

Files: .pdf,application/pdf. Count: 2–2.

- `dpi` — Comparison quality (select). Choices: 90, 110, 150.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Comparison PDF
- Change report

## Local execution

Both files are rendered with pdf.js and diffed pixel by pixel; text is compared word by word.

Open [Compare PDF](https://tools.harshalsawant.com/en/tools/compare/) or call the local MCP tool `compare`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: diff, changes, versions, revision, side by side.
