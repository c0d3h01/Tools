# Tools design system

Neutral ink on white, or near-white on near-black, in the system font. The reasoning is in [design-principles.md](design-principles.md).

Every value lives in `src/styles/tokens.css`. `scripts/lint-tokens.mjs` rejects raw colours and font sizes anywhere else, and `tests/unit/tokens.test.ts` checks the contrast of every pair in both themes.

## Foundations

**Colour.** The comments in `tokens.css` say what each token is for. The dark theme changes colours only.

**Type.** One family and five sizes:

| Token | Use |
| --- | --- |
| `--text-3xl` | The page's title, weight 600 |
| `--text-lg` | Section headings, weight 600; the opening paragraph |
| `--text-md` | Everything else; tool names and buttons at weight 500 |
| `--text-sm` | Help, details, group names, the footer |
| `--text-xs` | Key hints only |

Don't set letter spacing. `--tracking-optical` applies to every element and follows its size.

**Layout.** The header, every page and the footer share one container (`--shell`, `--gutter`). Text stops at `--measure`. There are two breakpoints: 40rem and 64rem.

## The logo

The T-square: the letter T as the drafting tool, on a rounded ink tile that reverses in dark mode. `public/favicon.svg` and `src/components/Logo.astro` hold the same shapes, so change both. `npm run assets` renders the PNG icons and the share image from the favicon; keep its `head` and `blade` classes. Don't recolour, rotate, outline or stretch it.

## Components

### Tool list (`ToolIndex.astro`)

- One search field, one file button, then the groups in columns: two on phones, four from 64rem. `detailed` adds each tool's tagline, for `/tools/`.
- Typing matches the start of any word in the name, group and keywords. ↑ and ↓ move, Enter opens, Esc clears.
- A chosen file, or one dropped anywhere on the page, leaves the tools whose `accept` and `maxFiles` allow it, and goes along to the tool picked next.
- On a page with the list, `/` goes to its field and the header leaves out its search button.

### Search (`Search.astro`)

- A dialog for every other page, opened with `/`, Ctrl/⌘+K or any `[data-search]` button. It loads `/search-index.json` when first wanted.

### Tool page (`tools/[id].astro`, `ToolRunner.svelte`, `Results.svelte`)

- **From 64rem:** files on the left, options and the run button on the right. The options stay in view and scroll inside themselves when long.
- **Below 64rem:** files, options, run button. On phones the run button stays at the bottom of the screen.
- **Results** keep the same two columns: the files made, then the report and next steps.
- `[id].astro` passes only the fields named in `RunnerTool`. Add one there when the form needs it.

### Editors (`src/components/editors/`)

- `AreaStage.svelte` is the one component for areas on a picture: a single frame for cropping, or several solid areas for redaction. Handles reach 10px with a mouse and 22px with a finger.
- Every area is a button. Arrow keys move it, Shift with the arrows sizes it, and Delete removes a redaction area. Say so in the help text below the picture.
- Always keep a typed way to do the same thing, such as margins or page numbers.
- A picture takes at most 65% of the screen's height, so a phone can still scroll the page from beside it.

### Buttons

`btn--primary` for the one main action, `btn--ghost` for the others and `btn--quiet` for icon buttons and toggles. `btn--lg` is for the button that starts or runs a tool. Labels never wrap.

## Before shipping a visual change

`npm run check`, `npm test` and `npm run test:e2e` cover tokens, contrast and the main layouts. Check the rest by hand:

- [ ] Screenshots at 1440px and 390px, light and dark, with no sideways scroll.
- [ ] Everything can be reached and used by keyboard alone.
- [ ] Every tool still fits on the first screen at 1440 × 900.
- [ ] The page got no heavier without a reason.
