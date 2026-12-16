# Architecture

Tools is a static Astro site with Svelte islands. All document and image work happens in the browser. A small Cloudflare Worker serves the site and answers `/api` for the few features that need a server.

```
 catalog (what tools exist)          engine (what tools do)
 src/catalog/tools.ts  ──────────►  src/engine/registry.ts ──► src/engine/tools/*.ts
        │                                     ▲
        ▼                                     │ runTool(id, files, options)
 pages, search, palette ──► ToolRunner.svelte ┘
                                │
                     src/engine/client.ts
                       ├── Web Worker (worker.ts): Tools core (Rust), pdf-lib, qpdf, OffscreenCanvas
                       └── main thread: pdf.js, tesseract.js, DOMParser, fetch to /api
```

## The catalog

`src/catalog/tools.ts` is the single source of truth. Each entry says:

- identity and copy: `id`, `name`, `short`, `tagline`, `description`, `how`, `tips`;
- where it is filed: `group` (one of the seven groups in `GROUPS`) and `popular`;
- what it accepts: `accept`, `multiple`, `minFiles`, `maxFiles`;
- the form: `fields`, each with a type (`toggle`, `range`, `segment`, `cards`, `select`, `pages`, `number`, `text`, `color`, `asset`...), a default, and optional `when` to show it only for certain values;
- where it runs: `runtime` (`device`, `ai` or `cloud`);
- special UI: `special` mounts a dedicated panel.

The tool pages (`src/pages/tools/[id].astro`), the tools index, the header menu, the command palette, `search-index.json` and the sitemap are all generated from it. `ToolRunner.svelte` builds the form from `fields`, so most tools need no UI code.

## The engine

`src/engine/registry.ts` lists every tool twice over: `WORKER_TOOLS` run in a dedicated Web Worker, `MAIN_TOOLS` on the page. A tool goes in the worker unless it needs pdf.js text, tesseract, `DOMParser` or the network; drawing PDF pages is done by the core and works in the worker. pdf.js and tesseract still do their heavy work in their own workers.

`src/engine/client.ts` gives both paths the same call: `runTool(id, files, options, { onProgress, signal, assets })`. Inputs and outputs are `{ name, type, bytes }`. Output buffers are transferred, not copied, so large files cost no extra memory on the way back.

A tool is a function:

```ts
type ToolRun = (files: InputFile[], options: ToolOptions, ctx: ToolContext) => Promise<ToolResult>;
```

It returns `files` (bundled into a ZIP by `bundle()` when there are several), an optional `report` of label/value rows shown with the result, optional `text` and optional `data`.

Errors are `ToolError`s with a stable `code` and a message written for the person. `errors.ts` serialises them across the worker boundary.

### Tools core (Rust and WebAssembly)

The tool logic is moving into Tools' own Rust library, built to WebAssembly in the separate `tools-core` repository. Its build is committed here in `vendor/tools-core/` (`tools-core.wasm`, the separate PDF drawing module `tools-core-pdf.wasm`, a small JavaScript bridge, its types, `manifest.json` with the source commit and checksums, and the licence). `npm run vendor` copies both `.wasm` files to `/vendor/tools-core/`.

`src/engine/core.ts` loads it. The worker and the main-thread runner await `loadCore()` before every tool, so engine code (such as `bundle()`) can call `core(op, args)` synchronously. Arguments and answers are plain values, strings, numbers, lists, maps and byte arrays. A failure throws a `CoreError` with a stable `kind` (such as `json_syntax` or `base64_character`) and details; the tool turns it into a `ToolError` with words for the person. Vitest loads the committed build in `tests/unit/setup.ts`.

Today the core does Base64, file sniffing, JSON formatting, CSV and JSON conversion, ICO packing, ZIP building and unpacking (`util/zip.ts`, used by `bundle()`, the ZIP tools and the Office readers and writers), QR codes, MD5 and CRC32, PNG encoding, TIFF decoding, image sizes, trimming, quarter turns and flips, transparency checks and lossless metadata removal. The browser still decodes other image formats, draws and encodes JPEG and WebP.

PDF pages are drawn by the core too, in its own module so tools that never draw pages don't download it. `pdf/draw.ts` loads `tools-core-pdf.wasm` on first use, opens a document with `openDrawing()` and draws pages to RGBA pixels or a canvas. Fonts that a PDF names but doesn't embed are drawn with Liberation Sans, Serif and Mono (committed in `vendor/fonts/liberation/`, OFL); a page fetches only the faces it needs. pdf.js is still used to read text positions.

To update it, copy the six files from the `dist` branch of `tools-core` into `vendor/tools-core/` and run the tests; the unit tests check each `.wasm` against its manifest.

### Shared engine code

| Folder | What it holds |
| --- | --- |
| `pdf/` | Opening and saving with passwords, drawing pages (`draw.ts`), page geometry, image discovery and decoding, content-stream reading, outlines (bookmarks) carried through merge and split. |
| `office/` | DOCX, PPTX and XLSX reading and writing. |
| `text/` | Reading order and structure from pdf.js text items (columns, headings, tables). |
| `layout/` | Text flow for documents Tools writes. |
| `util/` | Files and names, page ranges, image sniffing and decoding, lossless metadata stripping, XML. |

Keep helpers pure where possible. Pure code runs in Vitest under Node; anything that needs `OffscreenCanvas` is only tested end to end.

### Image tools

`tools/photo.ts` holds Compress, Resize, Convert, Crop, Rotate and Remove photo data. They decode with `createImageBitmap` (EXIF orientation applied), draw on `OffscreenCanvas` and encode with `convertToBlob`. Notable details:

- **Target size.** Compress bisects JPEG/WebP quality between 0.2 and 0.95 for the highest quality that fits, then steps the dimensions down 15% at a time only if needed.
- **Lossy PNG.** PNG quality maps to a palette size quantised by UPNG, which keeps transparency and sharp edges.
- **Rotate** turns and mirrors in the Tools core, which moves whole pixels for quarter turns, so nothing is resampled.
- **Never bigger.** If a re-encode in the same format is larger than the input, the original is returned.
- **Downscaling** halves in steps before the final draw so detail doesn't alias.
- **Trim** reads the border colour from the four corners and finds the content box with a tolerance.
- **Remove photo data** is lossless for JPEG, PNG and WebP (the Tools core drops the metadata segments and copies pixel data byte for byte; `util/metadata.ts` calls it). A rotated JPEG keeps a tiny orientation-only EXIF block so it still displays upright.

## The server

`worker/index.ts` is the Cloudflare Worker. It serves the static build and handles:

- `/api/ai/summarize`, `/api/ai/translate`, `/api/ai/chat`: Workers AI. Only extracted text is sent, never the file.
- `/api/render/pdf`: HTML to PDF through Browser Run, for web addresses and high-fidelity mode.
- `/api/health`.

`worker/guard.ts` checks the request origin, applies per-client rate limits and caps request sizes. The site works without the Worker: AI tools fall back to on-device summaries or report that the service is unavailable.

## Styling

`src/styles/tokens.css` defines primitives, semantic tokens and component tokens. Nothing else may use raw colours or font sizes; `scripts/lint-tokens.mjs` enforces this and `tests/unit/tokens.test.ts` checks contrast. See [design-system.md](design-system.md).

## Assets

`npm run vendor` copies runtime assets into `public/vendor` (generated, not committed): the Tools core from `vendor/tools-core` and the Liberation fallback fonts from `vendor/fonts/liberation`, and from npm packages the pdf.js worker, CMaps and standard fonts, tesseract core and language data, qpdf WebAssembly and document fonts. Everything is served from Tools' own origin, so the Content Security Policy can stay strict.

`npm run assets` renders the favicon set, the social image and the product screenshots from the built site.

## Tests

- `tests/unit`: Vitest, Node. Fixtures in `testdata/`.
- `tests/e2e/run.mjs`: opens every tool page in Chromium against `astro preview`, uploads a fixture, runs it and checks the downloads. Pass tool ids to run a subset.
- `tests/e2e/ui.mjs`: navigation, theme, palette, layout overflow and page-error checks at desktop and phone sizes.
