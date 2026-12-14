# Open a ZIP

Extract the files from a ZIP archive and download them one by one, which helps most on phones and tablets.

## When to use it

Inspect an archive and save its contents locally.

## Inputs

Files: .zip,application/zip,application/x-zip-compressed. Count: 1–1.

## Outputs

- Files from the ZIP

## Local execution

fflate reads the archive in a background thread. Folders are flattened; system clutter such as __MACOSX is skipped.

Open [Open a ZIP](https://tools.harshalsawant.com/en/tools/unzip/) or call the local MCP tool `unzip`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: unzip, extract, open zip, decompress, archive, zip file.
