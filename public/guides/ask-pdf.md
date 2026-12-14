# Ask a PDF

Find passages that match your question, with page citations.

## When to use it

Find the source pages for a question using terms from the document.

## Inputs

Files: .pdf,application/pdf. Count: 1–1.

- `password` — Document password (password). Used on this device to open an encrypted file. It is never sent anywhere.
- `question` — Search terms or question (required).

## Outputs

- Excerpts with page citations
- Transcript download

## Local execution

Local keyword ranking finds excerpts. If no terms match, it shows the opening passages.

Open [Ask a PDF](https://tools.harshalsawant.com/en/tools/ask-pdf/) or call the local MCP tool `ask-pdf`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: question, answer, chat, rag, search.
