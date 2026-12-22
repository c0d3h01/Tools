# Tools design system

Tools reads like a well-kept workbench: neutral ink on white (or light grey on near-black), the system font, one accent, and a list of tools you can move through with the keyboard. The reasoning is in [design-principles.md](design-principles.md).

Every value lives in `src/styles/tokens.css`; look there for exact colours and sizes. `scripts/lint-tokens.mjs` rejects raw colours and font sizes anywhere else, and `tests/unit/tokens.test.ts` checks the contrast of every text, control and fill pair in both themes.

## Foundations

### Colour

| Token | Use |
| --- | --- |
| `--color-page`, `--color-surface` | Canvas, fields, rows |
| `--color-sunken` | Hover fills, neutral icon tiles, the report box |
| `--color-text`, `--color-text-muted` | Body and headings; taglines, meta, footer |
| `--color-accent`, `--color-accent-strong` | Primary buttons, switches, progress, the chosen card's edge, the drop area while dragging; the strong shade is for hover |
| `--color-on-accent` | Labels on the accent fill |
| `--color-accent-text` | Short accent copy and link hover |
| `--color-accent-tint` | Behind the selected thing |
| `--color-focus`, `--color-selection` | Focus outline; selected text |
| `--color-border-subtle`, `--color-border` | Hairline dividers; field edges at 3:1 |
| `--color-success`, `--color-warning`, `--color-danger` | Status only, always with text that says what happened |

Text, headings, links at rest and lines stay neutral.

Each tool group has a soft hue, `--group-<id>-text` on `--group-<id>-tint`; `[data-group]` sets them as `--_ink` and `--_tint` for anything inside. Use them only to label a group, in the search palette's dots and chip. Never use them on a tool's mark, a card, a heading or a background.

### Typography

One family, the platform's system font. `--font-mono` is for keyboard hints, code and short technical labels.

| Style | Token | Weight |
| --- | --- | --- |
| Page title | `--text-4xl`, `--text-3xl` | 600 |
| Section title, above a hairline | `--text-sm` | 600 |
| Lead, in muted colour | `--text-lg` | 400 |
| Body | `--text-md` | 400 |
| Dense UI, taglines | `--text-sm` | 400–500 |
| Meta; nothing renders smaller | `--text-xs` | 400–500 |
| Keyboard hints and tags, monospace caps | `--label-caps` | 500 |

Don't set letter spacing per style. `--tracking-optical` applies to every element and adjusts to its size.

### Layout, spacing, radius and elevation

- **Shell:** the header, every page and the footer share one full-width container with `--gutter` at each side, capped at `--shell`. No page narrows it. Text blocks stop at `--measure`.
- **Wide layouts start at 64rem.** Below that, pages stack in one column.
- **Spacing:** the `--space-*` tokens, with `--space-section` between sections.
- **Radius:** `--radius-sm` for rows and tags, `--radius-md` for buttons and fields, `--radius-lg` for the drop area and floating surfaces.
- **Elevation:** none on the page itself; hairlines separate things. `--shadow-float` is for floating chrome only.

## The mark

The mark is the "T-square": the letter T as the drafting tool, a head bar across the top and a ruled blade with alternating long and short ticks, on a rounded ink tile.

- **Sources:** `public/favicon.svg` and `src/components/Logo.astro` hold the same shapes, so change both. `npm run assets` renders the PNG icons and share image from the favicon; keep its `head` and `blade` classes.
- **Colours:** ink tile and paper T in light, reversed in dark. Never a brand colour.
- **Lockup:** the mark, a gap of a quarter of its width, then "tools" in lower case, semibold. Keep half the head's height clear around it.
- **Motion:** on hover the blade slides down like a ruler being drawn; on press the mark shrinks slightly.
- Don't recolour, rotate, outline or stretch it, or add ticks.

### Tool marks

Every tool has its own mark in the logo's language, in `src/components/marks.ts`, drawn by `ToolMark.astro` and `ToolMark.svelte`.

- **Grid:** 64 units, shapes inside 12–52, square corners, solid fills. Bars are 11 units where there is room and never under 4, so they hold at 18px.
- **The ruler:** where a mark has a sheet or a bar, alternating ticks are cut into one edge. They appear only from 32px up.
- **Direction:** "X to PDF" tools are an outlined sheet holding the source; "PDF to X" tools are a solid sheet with it cut out. Pairs mirror each other (Make a ZIP solid, Open a ZIP outlined).
- **Use:** on the ink tile (`tile`) in the tool page head and the search preview; the bare shape in `--color-text` in every list.

## Motion

Motion answers a person's action. Nothing moves on its own except progress and one load reveal; scroll-driven motion follows the scroll.

Every transform runs on a spring, written as `transition: transform var(--motion-move)`. Colour and opacity use the `--duration-*` tokens. `src/lib/spring.ts` generates the spring tokens, and `tests/unit/spring.test.ts` fails if they drift.

| Token | Use |
| --- | --- |
| `--motion-move` | Anything that travels: sheets, dialogs, toasts, panels |
| `--motion-snappy` | Small controls letting go after a press, icons, menus |
| `--spring-bouncy` | Only after momentum, or for something physical |
| `--motion-press` | Pressing in |

| Moment | Motion |
| --- | --- |
| Press on a button, row or link-button | Scales to 0.97–0.99 at once, springs back on release |
| Pointer or arrow keys over the tool list | The name is underlined; nothing moves |
| Content arrives (first load, results, suggestions, "More options") | Rises 4–8px and fades in, items 35–60ms apart; closing is instant |
| A file is dragged over the drop area | Solid accent border, tinted background, slight scale up |
| The tools sheet is dragged on a phone | Follows the finger, resists past open, and closes if its projected resting point is past halfway |
| A toast arrives and leaves | Rises into the corner on wide screens, drops in under the top bar on phones; leaves the way it came |
| Theme changes | The new theme spreads in a circle from the theme button |
| A tool opens from the list | The row's icon and name travel into the page head; Back reverses it |
| Sections scroll into view | Fade up while entering, scroll-driven |

Under `prefers-reduced-motion: reduce` the springs become 0ms, scroll-driven movement is off, and fades stay. Theme and page changes still cross-fade.

### Haptics

Call `haptic()` from `src/lib/haptics.ts` in the same task that changes the screen: `success` when a run finishes, `error` for an error or danger toast, `commit` when the tools sheet commits to closing. Nothing else vibrates.

### Materials

| Token | Use |
| --- | --- |
| `--material-page`, `--material-surface` with `--material-blur` | Chrome that content scrolls under: the header, the sticky run bar |
| `--material-thick` with `--material-thick-blur` | Floating surfaces: the tools sheet and menu, the palette, dialogs |
| `--material-dark` with `--material-blur` | Toasts |
| `--material-sheen` | Light on the top edge of a floating material, added to its `box-shadow` |

Use these tokens for any translucent surface. They turn solid under `prefers-reduced-transparency: reduce` and gain a strong edge under `prefers-contrast: more`.

## Components

### Tool list (`ToolIndex.astro`)

- A filter field, then one section per group. A row is the mark, the name with an optional `Web` tag, and the tagline, with no box, border or shadow.
- One column on phones, then two, three and four as the screen widens. A group never splits across columns.
- `/` focuses search. In the filter, ↑ and ↓ move through rows in reading order, down a column and then to the next; Enter opens the row and Esc clears the filter.

### Tools drawer (`ToolsDrawer.astro`)

- On wide screens, a panel that grows out of the Tools button: groups on the left, the chosen group's tools on the right. On phones and tablets, a sheet from the right with every group stacked.
- It opens on the current tool's group. Hovering a group or pressing ↑ ↓ Home End switches it, with no animation.
- Esc, the scrim, a click outside or opening search closes it and returns focus to the trigger.
- The sheet can be dragged away to the right and caught while it closes. Vertical drags scroll, and a drag that ends over a link doesn't open it.

### Tool page (`tools/[id].astro`, `ToolRunner.svelte`, `Results.svelte`)

- **Head:** the mark on its tile, breadcrumb, name and tagline, with a chip that says "On your device" or "Web".
- **Workbench, from 64rem:** files and text areas in the main pane, options in a sticky rail with one field to a row. Long option lists scroll inside the rail, so the run button is always in view. A tool with no options keeps the rail.
- **Results** keep the same shape: what was made on the left, the report and next steps in the rail.
- **Below 64rem** it stacks as files, options, run button. On phones the run button rides in a sticky bar at the bottom.
- **Details** follow the workbench: what it does, how it stays private, tips, then the group's other tools.

### Controls

- **Buttons:** Primary (accent fill), Ink, Default (hairline), Ghost, Quiet and Danger. Hover changes apply to fine pointers only. Loading sets `aria-busy` and keeps the label. Labels never wrap, and primary actions fill the width below 640px.
- **Drop area:** a dashed hairline box with "Nothing is uploaded" close to it.
- **Fields:** an error shows a danger border and a message below, linked with `aria-describedby`.

## Before shipping a visual change

`npm run check`, `npm test` and `npm run test:e2e` cover tokens, contrast and the main layouts. Check the rest by hand:

- [ ] Screenshots at 1440px and 390px, light and dark, with no sideways scroll.
- [ ] By keyboard alone, everything can be reached and used, with a visible 2px focus outline at every stop.
- [ ] Touch targets are at least 44 × 44px (`--size-hit`).
- [ ] With reduced motion on, it still makes sense.
- [ ] Every moving thing can be caught and reversed mid-way.
- [ ] There is one bold element on each screen you touched.
