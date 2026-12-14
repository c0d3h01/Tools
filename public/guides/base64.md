# Base64 encode or decode

Turn any file or text into Base64, optionally as a data: URI for HTML and CSS, or turn Base64 back into the original file. The file type is detected from its contents.

## When to use it

Encode binary data for a text field or restore bytes from Base64.

## Inputs

Optional files: any format. Count: 0–1.

- `mode` — Direction (segment). Choices: "encode", "decode".
- `text` — Or paste text (textarea).
- `dataUri` — Make a data: URI (toggle). For embedding a picture or font straight into HTML or CSS.
- `wrap` — Break lines at 76 characters (toggle). The MIME email style.

## Outputs

- Text file, or the decoded file

## Local execution

Encoding and decoding run in a background thread. Standard and URL-safe Base64 both decode, with or without padding.

Open [Base64 encode or decode](https://tools.harshalsawant.com/en/tools/base64/) or call the local MCP tool `base64`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: base64, encode, decode, data uri, data url, image to base64, base64 to image, base64 to pdf, embed.
