# Tools

Free, open-source PDF and image tools that run in your browser. Merge, split, compress, convert, watermark, redact and OCR your documents, and shrink, resize, crop or clean your photos, without uploading anything.

**Use it at https://tools.harshalsawant.com.** No account, no ads, no tracking.

## Your files stay on your device

49 of the 50 tools run entirely in your browser tab. The file is read into the tab's memory, processed there and handed back as a download. Nothing is sent anywhere.

The exception is HTML to PDF. Given a web address, or in high-fidelity mode, it sends the address or the HTML to Cloudflare Browser Run.

The full details are in the [privacy policy](https://tools.harshalsawant.com/privacy/).

## What you can do

| Group | Tools |
| --- | --- |
| Organize | Merge, split, remove or extract pages, rotate, crop, N-up, booklet |
| Edit | Watermark, page numbers, metadata, fill a form, export form data |
| Convert | Word, PowerPoint, Excel, CSV, images and HTML to PDF; PDF to Word, PowerPoint, Excel, images, text and Markdown; extract images |
| Images | Compress (with a target file size), resize, convert between JPG, PNG and WebP, crop or trim, rotate, remove location and camera data, make a favicon set |
| Optimize | Compress, repair, OCR, PDF/A, flatten |
| Secure | Protect with AES-256, unlock, redact, compare |
| Files & data | Checksums (SHA-256, SHA-1, SHA-512, MD5, CRC32) with verify and compare, make or open a ZIP, Base64 encode and decode, format and validate JSON, CSV to JSON, JSON to CSV, QR codes |

## Use it in your own app

The same 50 tools come as a package for websites, Node, the command line and AI agents. Everything runs on your side, and this site's server is never involved. See [packages/tools](packages/tools/README.md).

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md). How the code fits together is in [docs/architecture.md](docs/architecture.md).

## Problems and requests

- **Something broken or missing?** [Open an issue](https://github.com/c0d3h01/tools/issues/new/choose). Please don't attach documents with personal information.
- **Security problem?** Report it privately, as described in [SECURITY.md](SECURITY.md).
- **Releases** and what changed in each are on the [releases page](https://github.com/c0d3h01/tools/releases). The version you're using is shown at the bottom of every page.

## Sponsor

Tools has no ads, tracking or paid tier. If it saves you time, you can [sponsor it on GitHub](https://github.com/sponsors/c0d3h01), monthly or once.

## Run your own copy

Tools is a static Astro site with a small Cloudflare Worker for web capture. You need Node 22 or later.

```sh
npm ci
npm run dev        # http://localhost:4321
npm run preview    # build and serve with the Worker, including /api
```

`npm run deploy` builds and deploys to your own Cloudflare account with Wrangler. `wrangler.jsonc` lists the bindings it needs.

## License

Copyright 2026 Harshal Sawant. Licensed under the [Apache License 2.0](LICENSE). Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
