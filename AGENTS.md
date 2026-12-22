# Working on Tools

Tools is a static Astro site with Svelte islands: 50 PDF and image tools that run in the browser. Files are processed on the person's device, and only HTML capture talks to a server. A change that uploads a user's file is a bug.

## Commands

Node 22 or later. `npm run vendor` copies engine assets into `public/vendor`; run it once after `npm ci`, because the unit tests and the build need them.

| Task | Command |
| --- | --- |
| Dev server | `npm run dev` → http://localhost:4321 |
| Types, Svelte and token lint | `npm run check` |
| Everything, before a merge | `npm run verify` (add `-- --core` for the Rust core too) |
| Unit tests | `npm test`, or one file: `npx vitest run tests/unit/photo.test.ts` |
| Build | `npx astro build` |
| End-to-end, everything in Chromium | `npm run test:e2e` (needs a build) |
| End-to-end, some tools | `node tests/e2e/run.mjs merge compress-image` (needs a build) |
| Rebuild the Rust core | `npm run core:build` (needs rustup) |
| Build the npm package and its guides | `npm run sdk:build` |
| Test the npm package as installed | `npm run sdk:test` (about 25 seconds) |
| Core tests; lint | `npm run core:test`; `npm run core:lint` |
| Icons and social image | `npm run assets` |

- `npm run check` and `npm test` are independent, so run them at the same time. E2e runs share one preview server, so run those one at a time.
- While fixing a failure, re-run only the failing file or tool. Run the full set once at the end.
- If a preview server is left running, stop it with `npx astro preview stop`.
- `npm run deploy` publishes the live site, and `npm version` pushes a tag that publishes a release. Run either only when asked.

## Where things live

- `src/catalog/tools.ts`: every tool's name, group, form fields, accepted files and copy. Pages, search and the sitemap are generated from it.
- `src/engine/registry.ts`: maps a tool id to its implementation, in the Web Worker or on the main thread.
- `src/engine/tools/*.ts`: the implementations. The other `src/engine` folders are shared helpers.
- `src/components/ToolRunner.svelte`: renders any tool's form from its catalog entry.
- `src/components/editors/`: the interactive editors (crop, redact, page picking). Their geometry is in `core/crates/editor`.
- `src/styles/tokens.css`: every colour, size, font and motion value.
- `packages/tools/`: the npm package: library, command, MCP server and the guides that tell agents which tool to use.
- `worker/`: the Cloudflare Worker behind `/api`.
- `core/`: the Rust core and its JavaScript side. `core/modules/` is its committed build; never edit that by hand.

Read the guide for the area you're changing:

- Engine or Worker: [docs/architecture.md](docs/architecture.md)
- Rust core: [core/README.md](core/README.md) and [core/docs/writing-a-library.md](core/docs/writing-a-library.md)
- The npm package: [docs/architecture.md](docs/architecture.md#the-npm-package)
- New tool: [docs/adding-a-tool.md](docs/adding-a-tool.md)
- Anything visual: [docs/design-principles.md](docs/design-principles.md) and [docs/design-system.md](docs/design-system.md)

## Rules

- **Privacy.** Tools run on the device. Anything that sends data needs `runtime: "cloud"` in the catalog and a line in `src/pages/privacy.md`.
- **Tokens.** Raw colours and font sizes belong only in `tokens.css`; `npm run check` fails otherwise. Mark a deliberate exception on the same line with `/* token-exempt: reason */`.
- **Contrast.** Add new text and fill pairs to `tests/unit/tokens.test.ts`, which checks WCAG AA.
- **Errors.** Throw `ToolError` or `invalid(...)` with a sentence that says what to do next, so a raw exception never reaches the page.
- **Long loops** call `throwIfAborted(ctx.signal)` and `ctx.progress(...)`.
- **Several outputs** go through `bundle()`, so the person also gets one ZIP.
- **Core.** Commit the rebuilt `core/modules/` with any change to `core/`. `npm test` fails if they differ.
- **Package guides.** `packages/tools/docs/tools` and `choosing.md` are generated: change the catalog or `packages/tools/src/choosing.ts`, then run `npm run sdk:build`.
- **Tests.** Pure logic gets a Vitest test. A new tool gets a case in `tests/e2e/run.mjs`.
- **Visual changes** need screenshots at 1440px and 390px, in light and dark.
- **Interface copy.** Plain words, sentence case, active verbs. Buttons say what happens ("Compress image") and results echo it.
- **No inspiration credits.** Don't name other products or sites as references in the repo or the interface.

## Commits and pull requests

- One commit per change, with an imperative subject under 72 characters and a short body saying why.
- No co-author trailers, session links or "generated with" lines.
- `npm run check` and `npm test` pass before a push, and `npm run verify` before a merge. GitHub only runs lints, so nothing else catches a failing test.
