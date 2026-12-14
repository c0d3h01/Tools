# Third-party notices

Tools itself is licensed under the Apache License 2.0 (see `LICENSE`). The
components below are shipped to browsers or used for local integrations.
Full license texts are included in each package in `node_modules` and in the
built assets' license comments.

## Document fonts (SIL Open Font License 1.1)

Copied to `public/vendor/fonts/` at build time from the `@expo-google-fonts/*`
packages and embedded into PDFs that contain non-Latin text: Noto Sans, Noto
Sans Devanagari, Noto Sans Arabic, Noto Sans SC, Noto Sans JP and Noto Sans KR.
Copyright 2022 The Noto Project Authors (https://github.com/notofonts).

## Engine libraries (run in the browser)

| Component | Version | License | Source |
| --- | --- | --- | --- |
| PDF.js (`pdfjs-dist`), incl. CMaps, standard fonts, OpenJPEG/JBIG2/QCMS wasm | 6.5 | Apache-2.0 | https://github.com/mozilla/pdf.js — Copyright Mozilla Foundation |
| pdf-lib, Cantoo fork (`@cantoo/pdf-lib`) | 2.11 | MIT | https://github.com/cantoo-scribe/pdf-lib — Copyright Andrew Dillon and contributors |
| fontkit, Cantoo fork (`@cantoo/fontkit`) | 2.0 | MIT | https://github.com/cantoo-scribe/fontkit — Copyright Devon Govett |
| pako (via pdf-lib) | 1.0 | MIT and Zlib | https://github.com/nodeca/pako |
| qpdf, WebAssembly build (`@neslinesli93/qpdf-wasm`) | 0.3 | ISC (build); qpdf itself is Apache-2.0 | https://github.com/neslinesli93/qpdf-wasm, https://github.com/qpdf/qpdf — Copyright Jay Berkenbilt |
| Tesseract.js and tesseract.js-core | 7.0 | Apache-2.0 | https://github.com/naptha/tesseract.js; Tesseract OCR is Apache-2.0, Copyright Google and contributors |
| fflate | 0.8 | MIT | https://github.com/101arrowz/fflate — Copyright Arjun Barrett |
| UTIF.js (`utif`) and UPNG (bundled with pdf-lib) | 3.1 | MIT | https://github.com/photopea/UTIF.js — Copyright Photopea |
| Svelte | 5 | MIT | https://github.com/sveltejs/svelte |
| Astro (build tool; island runtime ships to the browser) | 7 | MIT | https://github.com/withastro/astro |

Tesseract language data is bundled from @tesseract.js-data packages under Apache-2.0.

## Icons

The interface icons in `src/components/icons.ts` are original to Tools and
licensed under Apache-2.0 with the rest of the project.
