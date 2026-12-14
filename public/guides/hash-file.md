# Hash a file

Work out the SHA-256, SHA-1, SHA-512, MD5 or CRC32 checksum of any file, compare it with the value from a download page, or check that several files are identical.

## When to use it

Compare a download against a trusted checksum.

Paste the checksum exactly as the download page shows it; extra words and file names are ignored.

Drop two or more files to check whether they are byte-for-byte identical.

## Inputs

Optional files: any format. Count: 0–50.

- `expected` — Compare with (text).
- `algorithms` — Algorithms (checks). Choices: "sha256", "sha1", "sha512", "md5", "sha384", "crc32".
- `text` — Or hash some text (textarea).

## Outputs

- Checksum list (TXT)

## Local execution

SHA digests use your browser's built-in Web Crypto; MD5 and CRC32 run in a background thread. Files of any size up to 512 MB stay on this device.

Open [Hash a file](https://tools.harshalsawant.com/en/tools/hash-file/) or call the local MCP tool `hash-file`. Supply files as objects with name, type and base64, and set the fields above in options. Use assets for file fields. See [integration instructions](https://tools.harshalsawant.com/integrations.md).

Search terms: checksum, hash, sha256, sha-256, sha1, md5, crc32, sha512, verify download, integrity, compare files, identical, fingerprint.
