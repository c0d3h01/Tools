# Contributing to Tools

Thanks for helping. Tools' promise is simple: your files stay on your device. Every change is judged against that first.

## Before you start

- **Bugs:** open an issue with the tool, the browser and what you expected. Don't attach documents that contain personal information; describe the file or make a small one that shows the problem.
- **New tools or large changes:** open an issue first so we can agree on the shape before you write code.
- **Security problems:** report privately, as described in [SECURITY.md](SECURITY.md).

## Set up

You need Node 22.

```sh
npm ci
npm run vendor     # copies the Tools core, pdf.js, OCR language data, qpdf and fonts into public/vendor
npm run dev        # http://localhost:4321
```

## Make the change

- Code layout and data flow: [docs/architecture.md](docs/architecture.md).
- New tools: [docs/adding-a-tool.md](docs/adding-a-tool.md).
- Anything visual: [docs/design-principles.md](docs/design-principles.md) for the thinking, [docs/design-system.md](docs/design-system.md) for tokens and components.

Keep pull requests focused. A fix and an unrelated refactor are two pull requests.

## Check it

```sh
npm run check      # TypeScript, Svelte and the design-token lint
npm test           # unit tests
npx astro build
npm run test:e2e   # runs every tool in Chromium
```

Add a unit test for any pure logic you write, and an e2e case in `tests/e2e/run.mjs` for a new tool. For UI changes, include before and after screenshots at desktop and phone widths in the pull request.

## Commit

- One logical change per commit, with an imperative subject under 72 characters ("Add target size to Compress image").
- Explain why in the body when it isn't obvious.
- Sign your commits if you can, and leave out generated-by trailers.

## Writing for the interface

- Plain words, sentence case, no jargon. "Remove photo data", not "Strip EXIF".
- Buttons say what happens; the result repeats the same verb.
- Errors say what went wrong and what to do next, without apologising.

## Licence

By contributing you agree your work is released under the [Apache License 2.0](LICENSE).
