# Tools

Free, open-source PDF and image tools that run in your browser. Merge, split, compress, convert, watermark, redact, OCR and ask questions of your documents, and shrink, resize, crop or clean your photos, without uploading anything.

**Use it at https://tools.harshalsawant.com.** No account, no ads, no tracking.

## Your files stay on your device

All 53 tools process files locally. Summaries select important sentences and document search retrieves excerpts with page numbers. Translation requires a desktop browser with the on-device Translator API. For HTML conversion, save a web page first or use the browser print dialog.

The English and Spanish workspaces are at `/en/` and `/es/`. The original links still work. See [local integrations](public/integrations.md) for CLI, JavaScript and MCP usage and the [agent index](public/llms.txt) for tool guides.

OCR language data is served from this site, so OCR also stays on the device.

The full details are in the [privacy policy](https://tools.harshalsawant.com/privacy/).

## What you can do

| Group | Tools |
| --- | --- |
| Organise | Merge, split, remove or extract pages, rotate, crop, N-up, booklet |
| Edit | Watermark, page numbers, metadata, fill a form, export form data |
| Convert | Word, PowerPoint, Excel, CSV, images and HTML to PDF; PDF to Word, PowerPoint, Excel, images, text and Markdown; extract images |
| Images | Compress (with a target file size), resize, convert between JPG, PNG and WebP, crop or trim, rotate, remove location and camera data, make a favicon set |
| Optimise | Compress, repair, OCR, PDF/A, flatten |
| Security | Protect with AES-256, unlock, redact, compare |
| Files & data | Checksums (SHA-256, SHA-1, SHA-512, MD5, CRC32) with verify and compare, make or open a ZIP, Base64 encode and decode, format and validate JSON, CSV to JSON, JSON to CSV, QR codes |
| AI | Summarise, translate, ask a PDF |

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md). How the code fits together is in [docs/architecture.md](docs/architecture.md), how to add a tool in [docs/adding-a-tool.md](docs/adding-a-tool.md), and the visual rules in [docs/design-system.md](docs/design-system.md).

## Problems and requests

- **Something broken or missing?** [Open an issue](https://github.com/c0d3h01/tools/issues/new/choose). Please don't attach documents with personal information.
- **Security problem?** Report it privately, as described in [SECURITY.md](SECURITY.md).
- **Releases** and what changed in each are on the [releases page](https://github.com/c0d3h01/tools/releases). The version you're using is shown at the bottom of every page.

## Run your own copy

Tools is a static Astro site. Use Node 22 as specified in .node-version.

```sh
npm ci
npm run dev        # http://localhost:4321
npm run preview    # build and serve as static assets
```

`npm run deploy` builds and deploys to your own Cloudflare account with Wrangler. `wrangler.jsonc` defines static hosting.

## License

Copyright 2026 Harshal Sawant. Licensed under the [Apache License 2.0](LICENSE). Third-party components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
