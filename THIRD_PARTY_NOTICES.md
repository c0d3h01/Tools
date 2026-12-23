# Third-party notices

Tools itself is licensed under the Apache License 2.0 (see `LICENSE`). The
components below are shipped to browsers as part of the site, or run in the
Cloudflare Worker. Their own licenses apply to them, not to Tools' code.
Full license texts are included in each package in `node_modules` and in the
built assets' license comments.

## Interface fonts (SIL Open Font License 1.1)

IBM Plex Sans and IBM Plex Mono, Copyright 2019 IBM Corp., are committed in
`ui/assets/fonts/` with their licence text and used by the Rust pages.

## Document fonts (SIL Open Font License 1.1)

Copied to `public/vendor/fonts/` at build time from the `@expo-google-fonts/*`
packages and embedded into PDFs that contain non-Latin text: Noto Sans, Noto
Sans Devanagari, Noto Sans Arabic, Noto Sans SC, Noto Sans JP and Noto Sans KR.
Copyright 2022 The Noto Project Authors (https://github.com/notofonts).

Liberation Sans, Liberation Serif and Liberation Mono 2.1.5 are committed in
`vendor/fonts/liberation/` (licence text alongside) and copied to
`public/vendor/fonts/liberation/`. Tools draws PDF pages with them when a PDF
uses a font it doesn't embed. Digitized data copyright (c) 2010 Google
Corporation; copyright (c) 2012 Red Hat, Inc. (https://github.com/liberationfonts).

## Engine libraries (run in the browser)

| Component | Version | License | Source |
| --- | --- | --- | --- |
| PDF.js (`pdfjs-dist`), incl. CMaps, standard fonts, OpenJPEG/JBIG2/QCMS wasm | 6.5 | Apache-2.0 | https://github.com/mozilla/pdf.js — Copyright Mozilla Foundation |
| pdf-lib, Cantoo fork (`@cantoo/pdf-lib`) | 2.11 | MIT | https://github.com/cantoo-scribe/pdf-lib — Copyright Andrew Dillon and contributors |
| fontkit, Cantoo fork (`@cantoo/fontkit`) | 2.0 | MIT | https://github.com/cantoo-scribe/fontkit — Copyright Devon Govett |
| qpdf, WebAssembly build (`@neslinesli93/qpdf-wasm`) | 0.3 | ISC (build); qpdf itself is Apache-2.0 | https://github.com/neslinesli93/qpdf-wasm, https://github.com/qpdf/qpdf — Copyright Jay Berkenbilt |
| fflate (via pdf-lib and fontkit) | 0.8 | MIT | https://github.com/101arrowz/fflate — Copyright Arjun Barrett |
| UPNG (bundled with pdf-lib) | 2.1 | MIT | https://github.com/photopea/UPNG.js — Copyright Photopea |
| Svelte | 5 | MIT | https://github.com/sveltejs/svelte |
| Astro (build tool; island runtime ships to the browser) | 7 | MIT | https://github.com/withastro/astro |

OCR language data (`*.traineddata`) is copied at build time from
`@tesseract.js-data/*`, served by this site and read by Tools' own OCR engine.
It is licensed Apache-2.0 by the Tesseract project, Copyright Google and
contributors.

## npm package (`packages/tools`)

The package includes the fonts, OCR language data (English) and engine libraries
listed above. It also uses:

| Component | License | Source |
| --- | --- | --- |
| parse5, entities | MIT; BSD-2-Clause | https://github.com/inikulin/parse5, https://github.com/fb55/entities |
| @napi-rs/canvas, which contains Skia | MIT; BSD-3-Clause | https://github.com/Brooooooklyn/canvas |
| MCP TypeScript SDK (`@modelcontextprotocol/server`) and the libraries bundled in it, incl. zod, Ajv and content-type | Apache-2.0; MIT | https://github.com/modelcontextprotocol/typescript-sdk |

## Worker

| Component | License | Source |
| --- | --- | --- |
| Hono | MIT | https://github.com/honojs/hono |

## Icons

The interface icons in `src/components/icons.ts` are original to Tools and
licensed under Apache-2.0 with the rest of the project.
