# Architecture

Tools is a static Astro site with Svelte islands. All document and image work happens in the browser. A small Cloudflare Worker serves the site and answers `/api` for web capture.

```
 catalog (what tools exist)          engine (what tools do)
 src/catalog/tools.ts  ──────────►  src/engine/registry.ts ──► src/engine/tools/*.ts
        │                                     ▲
        ▼                                     │ runTool(id, files, options)
 pages, search ───────────► ToolRunner.svelte ┘
                                │
                     src/engine/client.ts
                       ├── Web Worker (worker.ts): Tools core (Rust), pdf-lib, qpdf, OffscreenCanvas
                       └── main thread: pdf.js, OCR worker, DOMParser, fetch to /api
```

## The catalog

`src/catalog/tools.ts` is the single source of truth, typed in `types.ts` beside it. The tool pages, the tools index, search (`search-index.json`) and the sitemap are generated from it, and `ToolRunner.svelte` builds each form from the entry's `fields`. `special` adds what a plain form can't do: values read from the file (metadata, form filling), or an editor.

## Editors

Crop image, Crop PDF, Redact, Rotate and the page pickers show the file and let people work on it directly. `ToolRunner.svelte` loads `src/components/editors/` once a file is chosen, so a tool page's first load doesn't include it.

- **Geometry is Rust.** `AreaStage.svelte` reports the pointer or key; `core/crates/editor` decides which area and handle it is on, and where the area ends up. Each step is worked out from where the drag began, so rounding never adds up.
- **Pages are drawn off the main thread.** `src/engine/preview.ts` opens the PDF in its own worker, which draws with the same Rust renderer the tools use. Closing the preview ends the worker.
- **The form stays in charge.** Editors write ordinary option values: page lists, margins, or `areas`. A tool therefore runs the same whether people drag or type, and still runs if a preview can't be shown.

## The engine

`runTool(id, files, options, { onProgress, signal, assets })` in `client.ts` is the one way to run a tool. `registry.ts` decides where it runs: `WORKER_TOOLS` in a dedicated Web Worker, `MAIN_TOOLS` on the page. A tool belongs in the worker unless it needs pdf.js text, `DOMParser` or the network. pdf.js and OCR do their heavy work in workers of their own.

A tool is a function:

```ts
type ToolRun = (files: InputFile[], options: ToolOptions, ctx: ToolContext) => Promise<ToolResult>;
```

Inputs and outputs are `{ name, type, bytes }`. Output buffers are transferred, not copied, so large files cost no extra memory on the way back. A result has `files`, and optionally a `report` of label and value rows, `text` and `data`.

Errors are `ToolError`s with a stable `code` and a message written for the person. `errors.ts` carries them across the worker boundary.

### Tools core (Rust and WebAssembly)

Byte-level work (sniffing, ZIP, JSON and CSV, checksums, QR codes, PNG and TIFF, lossless metadata removal and more) is done by Tools' own Rust library, and logic is still moving there. It lives in `core/`, and its build is committed in `core/modules/`, so the site builds and deploys without Rust.

- `core.ts` loads it. `loadCore()` is awaited before every tool, so engine code can call `core(op, args)` synchronously.
- A failure throws a `CoreError` with a stable `kind`, such as `json_syntax`. The tool turns it into a `ToolError` with words for the person.
- PDF drawing (`tools-core-pdf.wasm`) and OCR (`tools-core-ocr.wasm`) are separate modules, loaded on first use, so other tools don't download them.
- `pdf/draw.ts` draws pages. Fonts a PDF names but doesn't embed are drawn with Liberation, and a page fetches only the faces it needs.
- To change it, edit `core/`, run `npm run core:build` and commit both. Unit tests compare the source with the fingerprint in `manifest.json`, and `npm run verify` rebuilds the modules and compares them byte for byte.

### Shared engine code

| Folder | What it holds |
| --- | --- |
| `pdf/` | Opening and saving with passwords, drawing pages, page geometry, images, content streams, bookmarks |
| `office/` | DOCX, PPTX and XLSX reading and writing |
| `text/` | Reading order and structure from pdf.js text items (columns, headings, tables) |
| `layout/` | Text flow for documents Tools writes |
| `util/` | Files and names, page ranges, image decoding, metadata stripping, XML |

Keep helpers pure where possible. Pure code runs in Vitest under Node; anything that needs `OffscreenCanvas` is only tested end to end.

### Image tools

`tools/photo.ts` decodes with `createImageBitmap` (EXIF orientation applied), draws on `OffscreenCanvas` and encodes with `convertToBlob`. Behaviour to preserve:

- **Target size** searches for the highest JPEG or WebP quality that fits, and shrinks the dimensions only if quality alone isn't enough.
- **Never bigger.** If a re-encode in the same format is larger than the input, the original is returned.
- **Lossy PNG** maps quality to a palette size, which keeps transparency and sharp edges.
- **Downscaling** halves in steps before the final draw, so detail doesn't alias.
- **Remove photo data** is lossless for JPEG, PNG and WebP. A rotated JPEG keeps a tiny orientation-only EXIF block so it still displays upright.

## The server

`worker/index.ts` handles `/api/render/pdf` (HTML to PDF through Browser Run) and `/api/health`. `worker/guard.ts` checks the request origin, applies per-client rate limits and caps request sizes. The site works without the Worker: HTML to PDF still typesets uploaded HTML on the device and reports that web capture is unavailable.

## Assets

`npm run vendor` fills `public/vendor` (generated, not committed) from `vendor/` and npm packages: pdf.js, OCR language data, qpdf and fonts. Each folder's name gets a hash of its contents, and `src/engine/vendored.ts` turns a path into its address, so browsers keep files for good but never use an outdated one. Never hard-code a `/vendor/` address. The Rust core is bundled from `core/modules/` instead, by `src/engine/modules.ts`, under names that contain a content hash. A page therefore always gets the modules its JavaScript was built with, even when the browser has cached an older deploy. Everything is served from Tools' own origin, so the Content Security Policy can stay strict.

## The npm package

`packages/tools` is the same engine for other people's apps: a library for browsers and Node, the `tools` command and an MCP server. It has no engine code of its own. `build.mjs` bundles `src/engine` and swaps the parts that belong to the site:

| Site | In the package |
| --- | --- |
| `src/engine/api.ts` calls this site's server | `host/no-server.ts`, which refuses |
| `src/engine/vendored.ts` gives `/vendor` addresses | `host/data-url.ts`: files next to the engine's code |
| `OffscreenCanvas`, `createImageBitmap`, `DOMParser` | In Node, `host/canvas.ts` and `host/dom.ts`, injected so the app's globals stay as they were |

In a browser, `dist/browser.js` is a small loader and the engine is a folder that the app serves itself. That way no bundler has to understand its workers and WebAssembly.

`src/options.ts` checks every option against the catalog. A form can't send a wrong option but code can, and one that is quietly ignored gives a wrong file. The tool guides in `docs/tools` and `docs/choosing.md` are written from the catalog by `npm run sdk:build`, and a unit test fails when they are out of date.

`npm run sdk:test` packs the package, installs it in an empty folder and runs every tool there in Node and in a Vite app in Chromium, along with the command, the MCP server and the types. It also runs the code samples in `packages/tools/docs/integrating.md`, which the site shows at `/developers/`.

## Tests

- `tests/unit`: Vitest in Node, with fixtures in `testdata/`.
- `tests/e2e/run.mjs`: uploads a fixture to every tool in Chromium, runs it and checks the downloads.
- `tests/e2e/ui.mjs`: the tool list, search, theme, overflow and page errors, from phone to desktop sizes.
- `tests/layout-shift/run.mjs`: records layout shifts on a slow connection. Run it by hand; `npm run verify` doesn't.
