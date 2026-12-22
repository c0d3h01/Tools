# Using this package as an agent

PDF, image and file tools that run on this machine. Nothing is uploaded, and inputs are never changed.

1. Choose: read [docs/choosing.md](docs/choosing.md), or run `npx @c0d3h01/tools find "<task>"`.
2. Check the options: read `docs/tools/<tool>.md`, or run `npx @c0d3h01/tools help <tool>`.
3. Run: `npx @c0d3h01/tools <tool> <files> --option value -o <folder> --json`, or `runTool(id, files, options)` in code.
4. Check the result before saying it is done, above all after `redact`, `ocr` and `pdf-to-excel`.

- Pages count from 1. Options are refused when they are unknown or would have no effect, so read the message and fix the call.
- Never put a password in a command: write it to a JSON file, pass `--options <file>`, and delete the file afterwards.
- If no tool fits, say so. There is no tool for signing, for editing the text of a PDF, or for turning a web address into a PDF.
