# Translate PDF

Translate the document paragraph by paragraph and rebuild it as a clean, selectable PDF plus a text file, with the right fonts for the target script.

## When to use it

Read a foreign-language document in a supported browser. Choose the actual source language.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `target` — Translate into (select, required). Choices: "en", "es", "fr", "de", "pt", "it", "nl", "hi", "mr", "ja", "ko", "zh", "ar", "ru", "tr".
- `source` — Source language (select). Choices: "en", "es", "fr", "de", "pt", "it", "nl", "hi", "mr", "ja", "ko", "zh", "ar", "ru", "tr".
- `pages` — Pages (pages). All pages unless you narrow the range.
- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.

## Outputs

- Translated PDF
- Translated TXT

## Local execution

Requires a desktop browser with the Translator API. A language pack may download on first use. Choose the source language before starting.

Open [Translate PDF](https://tools.harshalsawant.com/en/tools/translate/) or call the local MCP tool `translate`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: language, spanish, french, hindi, marathi, localize.
