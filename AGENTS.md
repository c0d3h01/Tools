# Working on Tools

Tools is a set of PDF and image tools that run in the browser. Files are processed on the device; only HTML capture talks to a server. Keep it that way: a change that uploads a user's file is a bug.

## Commands

Node 22 (see `.node-version`).

| Task | Command |
| --- | --- |
| Install | `npm ci` |
| Copy engine assets (Tools core, pdf.js, OCR language data, qpdf, fonts) into `public/vendor` | `npm run vendor` (run once before tests) |
| Dev server | `npm run dev` → http://localhost:4321 |
| Types, Svelte and token lint | `npm run check` |
| Unit tests | `npm test` (Vitest, `tests/unit`) |
| One unit file | `npx vitest run tests/unit/photo.test.ts` |
| Build | `npx astro build` |
| End-to-end, every tool in Chromium | `npm run test:e2e` |
| Some tools only | `node tests/e2e/run.mjs merge compress-image` |
| Regenerate icons, OG image, screenshots | `npm run assets` |

`astro preview` keeps running in the background. Stop it with `npx astro preview stop` before `npm run assets` or e2e if a port is busy.

## Where things live

- `src/catalog/tools.ts`: every tool's name, group, form fields, accepted files and copy. Pages, search, the command palette and the sitemap all read it.
- `src/engine/registry.ts`: maps a tool id to its implementation and says whether it runs in the Web Worker or on the main thread.
- `src/engine/tools/*.ts`: tool implementations. Each exports `ToolRun` functions: `(files, options, ctx) => Promise<ToolResult>`.
- `src/engine/pdf`, `office`, `text`, `layout`, `util`: shared engine code. Keep helpers pure so Vitest can run them in Node.
- `src/components`: Svelte and Astro UI. `ToolRunner.svelte` renders any tool's form from its catalog entry.
- `src/styles`: `tokens.css` (every colour, size and font), `base.css`, `components.css`, `site.css`.
- `worker/`: the Cloudflare Worker for `/api` (Browser Run).
- `tests/unit`, `tests/e2e`, `testdata`.
- `docs/`: architecture, adding a tool, design principles and the design system.

## Rules

- **Privacy first.** New tools run on the device. Anything that sends data needs `runtime: "cloud"` in the catalog and a line in `src/pages/privacy.md`.
- **Tokens only.** No raw colours or font sizes outside `src/styles/tokens.css`. `npm run check:tokens` fails otherwise. A deliberate exception needs a `/* token-exempt: reason */` comment.
- **Contrast.** New text and fill pairs go in `tests/unit/tokens.test.ts`, which checks WCAG AA.
- **Errors people can act on.** Throw `ToolError` (or `invalid(...)`) with a sentence that says what to do next. Never let a raw exception reach the page.
- **Cancellation and progress.** Long loops call `throwIfAborted(ctx.signal)` and `ctx.progress(...)`.
- **Several outputs** go through `bundle()` so the person also gets one ZIP.
- **Tests.** Pure logic gets a Vitest test. A new tool gets an e2e case in `tests/e2e/run.mjs`.
- **Copy.** Plain words, sentence case, active verbs. Buttons say what happens ("Compress image"), results echo it.
- **No inspiration credits.** Do not name other products or sites as references anywhere in the repo or the UI.

## Commits and pull requests

- One commit per change (a fix, a feature, a docs update), not one large commit.
- Imperative subject under 72 characters, a short body saying why.
- No co-author trailers, session links or "generated with" lines in commits or PR descriptions.
- Run `npm run check` and `npm test` before pushing; CI runs those plus the e2e suite.
