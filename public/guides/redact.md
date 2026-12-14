# Redact PDF

Search for terms or patterns, then rasterise the affected pages so hidden text is truly gone. A report records what was removed.

## When to use it

Remove sensitive text before sharing. Review the output for missed matches.

Redaction is permanent. Work on a copy and check the result before sharing.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `terms` — Words to find and redact (textarea). Each term is matched on every page, ignoring case.
- `patterns` — Also find (checks). Choices: "email", "phone", "card", "iban".
- `dpi` — Redacted page resolution (select). Choices: 150, 200, 300.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Redacted PDF
- Redaction report (JSON)

## Local execution

Matches are found with pdf.js text positions. Affected pages are rebuilt as images with the areas blacked out, so no text survives underneath.

Open [Redact PDF](https://tools.harshalsawant.com/en/tools/redact/) or call the local MCP tool `redact`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: black out, censor, hide, sensitive, gdpr, pii.
