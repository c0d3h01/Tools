# Fill PDF form

It reads the form and builds a proper input for each field: text, checkboxes, radio groups and lists. Values stay in the document.

## When to use it

Complete an interactive PDF form on your device.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `flatten` — Lock the values (flatten the form) (toggle).
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.
- `values` — Object mapping PDF form field names to values.

## Outputs

- Filled PDF

## Local execution

Fields are read and written with pdf-lib, and their appearances regenerated so every viewer shows your values.

Open [Fill PDF form](https://tools.harshalsawant.com/en/tools/fill-form/) or call the local MCP tool `fill-form`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: acroform, fields, checkbox, application, input.
