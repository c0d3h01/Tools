# Tools design system

## Context and goals

Tools is quiet, with one accent. It reads like a well-kept workbench: neutral ink on white (or light grey on near-black), the system's own font, ink, the colour of the mark, for the thing to do next, and a list of tools you can move through with the keyboard. Every page uses the full width of the screen. Nothing on the page is decoration; the tools are the content.

The system has three goals:

- The page loads with no web fonts, no images and no layout shift.
- Every colour pair passes WCAG 2.2 AA in both themes.
- Interaction states are explicit and work with the keyboard first.

All values live in `src/styles/tokens.css`. `tests/unit/tokens.test.ts` checks the contrast of every text, control and fill pair. `scripts/lint-tokens.mjs` rejects raw colours and font sizes outside the token file.

## Design tokens and foundations

### Colour

| Role | Token | Light | Dark | Use |
| --- | --- | --- | --- | --- |
| Page and surface | `--color-page`, `--color-surface` | `#FFFFFF` | `#0A0A0A` / `#111111` | Canvas, fields, rows |
| Sunken | `--color-sunken` | `#FAFAFA` | one step lighter than the page | Hover fills, neutral icon tiles, the report box |
| Text | `--color-text` | `#111111` | `#EDEDED` | Body and headings |
| Muted text | `--color-text-muted` | `#5E5E5E` | | Taglines, meta, footer |
| Accent | `--color-accent` | `#111111` | `#EDEDED` | Primary buttons, switches, range and check inputs, progress, the chosen card's edge, the drop area while dragging |
| Accent hover | `--color-accent-strong` | `#3D3D3D` | `#C4C4C4` | Primary buttons under the pointer |
| Text on accent | `--color-on-accent` | `#FFFFFF` | `#0A0A0A` | Labels on the accent fill |
| Accent text | `--color-accent-text` | `#3D3D3D` | `#EDEDED` | Short accent copy: the current legal page, the current drawer group, link hover (`--color-link-hover`) |
| Accent tint | `--color-accent-tint` | `#F0F0F0` | `#222222` | Behind the selected thing: the current drawer group, a chosen card, the drop area's icon tile |
| Focus | `--color-focus` | `#111111` | `#EDEDED` | 2px outline, 2px offset |
| Selection | `--color-selection` | `#DCDCDC` | `#3A3A3A` | Selected text, with `--color-text` on top |
| Lines | `--color-border-subtle`, `--color-border` | hairline / 3:1 | | Dividers and field edges |
| Success, warning, danger | `--color-success`, `--color-warning`, `--color-danger` | green, amber, red text shades | lighter shades | Status only |

Text, headings, links at rest and lines stay neutral. The accent is the only hue on a page apart from status and the group tiles below.

Each tool group has a soft hue, `--group-<id>-text` with `--group-<id>-tint` behind it (Organize green, Edit rust, Convert blue, Images violet, Optimize amber, Secure slate, Files & data teal). `[data-group]` sets `--_ink` and `--_tint` for anything inside it. Use them only to label a group: the search palette's dots and group chip. Never on a tool's mark (marks are ink), a card, a heading or a background.

### Typography

One family: the platform's system font (`system-ui`, San Francisco, Segoe UI, Roboto). `--font-mono` is the system monospace and is used for keyboard hints, code and short technical labels only.

| Style | Token | Size | Weight | Notes |
| --- | --- | --- | --- | --- |
| Page title | `--text-4xl` / `--text-3xl` | 32–48px fluid | 600 | Line height 1.1 |
| Section title | `--text-sm` | 14px | 600 | Plain text, sentence case, sits above a hairline |
| Lead | `--text-lg` | 20px | 400 | Muted colour |
| Body | `--text-md` | 16px / 1.55 | 400 | |
| Dense UI, taglines | `--text-sm` | 14px | 400–500 | |
| Meta | `--text-xs` | 12px | 400–500 | Nothing renders smaller |
| Label caps | `--label-caps` | 12px | 500 | Monospace; keyboard hints and tags only |

Tracking is not set per style. `--tracking-optical` (`0.035rem - 0.0367em`) is applied to every element and resolves at its own size: +0.01em at 12px, about 0 at 16px, -0.019em at 32px, -0.03em at 92px. The poster headline is 0.005em tighter still. `font-optical-sizing: auto` is on.

### Layout, spacing, radius and elevation

- **Shell:** the header (`.header__inner`), every page (`.page`) and the footer (`.site-footer__inner`) share one container: the full width less `--gutter` on each side, centred only once the screen is wider than `--shell` (120rem). No page narrows it. Reading width belongs to text blocks: prose and paragraphs stop at `--measure` (70ch).
- **Home:** from 64rem the headline sits beside the drop area, the tool list runs across the page under both, and the questions follow. Phones stack them in that order.
- **Other pages:** About and Sponsor set their sections in two or more columns from 64rem. Legal pages keep the sticky page list beside one column of text at `--measure`. The 404 sits at the left like any other page, with no card.
- **Spacing:** use the 4/8/12/16/24/32 tokens (`--space-1` … `--space-8`). Section rhythm uses `--space-section`.
- **Radius:** `--radius-sm` 6px for rows and tags; `--radius-md` 8px for buttons and fields; `--radius-lg` 12px for the drop area and floating surfaces.
- **Elevation:** there is none on the page itself. Hairlines separate things. `--shadow-float` is for floating chrome only (the search palette, menus, toasts).

## The mark

The mark is the "T-square": the letter T drawn as the drafting tool, a head bar across the top and a ruled blade down the middle with alternating long and short ticks, on a rounded ink tile. It sits on a 64-unit grid: the tile has a 15-unit radius, the head is 40 by 11 units at y 13, and the blade is 11 units wide from y 26 to 51, with ticks cut from its right edge.

- **Sources:** `public/favicon.svg` (it switches to the light tile in a dark system theme) and `src/components/Logo.astro` (the same shapes, coloured with theme tokens). `npm run assets` renders the PNG icons and the share image from the favicon, so change the shapes there and keep the `head` and `blade` classes.
- **Colours:** ink tile and paper T in light; `#EDEDED` tile and `#0A0A0A` T in dark. Never a brand colour.
- **Lockup:** the mark, a gap of a quarter of its width, then "tools" in lower case, system font, semibold, -0.025em tracking. Keep half the head's height of clear space around it.
- **Motion:** on hover (fine pointers only) the blade slides down 4 units over `--duration-base`, like a ruler being drawn; on press the mark scales to 0.94.
- **Don't:** recolour, rotate, outline or stretch it, or add more ticks.

### Tool marks

Every tool has its own mark in the logo's language, in `src/components/marks.ts`, drawn by `ToolMark.astro` and `ToolMark.svelte`.

- **Grid:** the logo's 64 units, shapes inside 12–52, square corners, solid fills. Bars are 11 units where there is room, never under 4 so they hold at 18px.
- **The ruler:** where a mark has a sheet or a bar, alternating long and short ticks are cut into one edge, as on the logo's blade. They appear only from 32px up.
- **Direction:** "X to PDF" tools are an outlined sheet holding the source (W, P, X, `</>`); "PDF to X" tools are a solid sheet with it cut out. Pairs mirror each other (Make a ZIP solid, Open a ZIP outlined).
- **Use:** on the ink tile (`tile`) in the tool page head and the search preview; the bare shape, in ink (`--color-text`), in every list. Marks never take a group colour, so they match the logo in light and dark. A new tool needs a mark; `tests/unit/marks.test.ts` fails without one.

## Motion

Motion answers a person's action, and moves like a physical object. Nothing moves on its own except progress and one load reveal; scroll-driven motion follows the scroll.

### Springs

Every transform runs on a spring. `src/lib/spring.ts` solves a damped spring from a damping ratio and a response (seconds) and turns it into a CSS `linear()` easing plus the time it takes to settle. The tokens are generated from it, and `tests/unit/spring.test.ts` fails if they drift.

| Token | Damping, response | Use |
| --- | --- | --- |
| `--motion-move` (`--spring-smooth`) | 1, 0.35s | Anything that travels: sheets, dialogs, toasts, panels |
| `--motion-snappy` (`--spring-snappy`) | 1, 0.2s | Small controls letting go after a press, icons, menus |
| `--spring-bouncy` | 0.8, 0.35s | Only after momentum or for something physical: a page turning |
| `--motion-press` | 100ms ease-out | Pressing in |

Use them as `transition: transform var(--motion-move)`. Colour and opacity keep the `--duration-*` tokens.

| Moment | Motion | Timing |
| --- | --- | --- |
| Press on any button, row or link-button | `scale(0.97)`–`scale(0.99)` in at once, springs back on release | `--motion-press` in, `--motion-snappy` out |
| Pointer or arrow keys over the tool list | The row's name is underlined; nothing moves | none |
| First load of the home and tools pages | Intro, drop area and list rise 6px and fade in, 60ms apart | `--duration-slow`; once |
| FAQ opens | Height animates with `interpolate-size` and the "+" turns 45° | `--duration-base` |
| Page scrolls | Content fades into the header (scroll edge), scroll-driven | tied to scroll |
| A file is dragged over the drop area | Border turns solid accent, background tints, `scale(1.01)` | `--motion-move` |
| The tools sheet is dragged on a phone | Follows the finger 1:1 after 10px; resists past open; on release, closes if the projected resting point is past halfway | A spring built at release that leaves at the finger's speed: damping 0.8 when closing, 1 when snapping back, response 0.3s |
| A run finishes | The results rise 8px into place and fade in; several downloads follow 40ms apart | `--motion-move`, `--duration-base` |
| A file is dropped on the home page | The suggestions fade in and the choices rise 4px, 35ms apart | `--motion-move`, `--duration-base` |
| "More options" opens | The extra fields drop 4px into place; closing is instant | `--motion-snappy`, `--duration-fast` |
| A run starts or ends | The run button and the progress row fade in place | `--duration-fast` |
| A toast arrives and leaves | Rises into the corner on wide screens, drops in under the top bar on phones; leaves the way it came | `--motion-move` in, 160ms out |
| Theme changes | The new theme spreads in a circle from the theme button; reduced motion cross-fades instead | view transition, `--spring-smooth` |
| A tool opens from the list | The row's icon and name travel into the tool page's head; Back plays it in reverse | cross-document view transition, `--motion-snappy` |
| Sections scroll into view | Tool groups, the questions and the tool details fade up 8px while entering | scroll-driven (`view()`); off under reduced motion |

Under `prefers-reduced-motion: reduce` movement stops and fades stay: the spring durations and `--duration-instant` become 0ms, the sheet, inspector, toasts, file rows, result seal and load reveal fade in place, and theme and page changes still cross-fade.

### Haptics

`haptic()` in `src/lib/haptics.ts` vibrates for three moments only: `success` when a run finishes (and for success toasts), `error` for an error or danger toast, `commit` when the tools sheet commits to closing. Call it in the same task that changes the screen. It is silent where there is no Vibration API.

### Materials

| Token | Use |
| --- | --- |
| `--material-page`, `--material-surface` with `--material-blur` | Chrome content scrolls under: the header, the sticky run and ask bars |
| `--material-thick` with `--material-thick-blur` | Floating surfaces: the tools sheet and menu, the palette, dialogs |
| `--material-dark` with `--material-blur` | Small heads-up surfaces: toasts |
| `--material-sheen` | Light on the top edge of a floating material; add it to its `box-shadow` |

Never put a translucent surface on another one.

## Component-level rules

### Tool list (`ToolIndex.astro`)

- **Anatomy:** a filter field across the page, then one section per group (title and count), then rows. A row is the tool's mark, the tool name with an optional `Web` tag, and the tagline under the name.
- **Columns:** one on phones, two from 48rem, three from 80rem, four from 104rem. Groups flow down a column and then into the next, and a group never splits across columns.
- **Keyboard:** `/` focuses search; in the filter, ↑ and ↓ move the active row in reading order (down a column, then to the top of the next), Enter opens it, Esc clears the filter.
- **Rule:** rows have no box, border or shadow. The active row (under the pointer or picked with the arrow keys) underlines its name; nothing slides. Row marks are ink.

### Tools drawer (`ToolsDrawer.astro`)

- **Anatomy:** opened from "Tools" in the header. On wide screens a panel under the header: groups with their count on the left, the chosen group's blurb and tools in two columns on the right, a link to the full list at the foot. On phones and tablets a sheet from the right with every group stacked.
- **Behaviour:** it opens on the group of the tool you are on. Hovering a group (fine pointers) or pressing ↑ ↓ Home End switches it. Esc, the scrim, a click outside or opening search closes it and returns focus to the trigger.
- **Motion:** the panel fades in and grows out of the Tools button (its `transform-origin` is set at the button when it opens); the sheet slides in on `--motion-move`. Switching groups does not animate: it is used many times in a row.
- **Gesture:** on phones and tablets the sheet can be dragged back off to the right, and caught and pulled back while it is still closing. Vertical drags scroll the list; a drag that ends over a link does not open it.

### Tool page (`tools/[id].astro`, `ToolRunner.svelte`, `Results.svelte`)

- **Head strip:** the tool's mark on its ink tile, the breadcrumb, the name and the tagline, with a small runtime chip on the right: "On your device" or "Web".
- **Workbench, from 64rem:** two panes and no card around them. The main pane takes the remaining width and holds the files, the form filler and any text the tool works on (text areas). It is at least `--workbench-height` (60dvh) tall, and the drop area grows to fill it until files arrive. The rail (`--rail-width`, 23rem) sits beside it behind a hairline, sticks under the header and holds the options, one field to a row, then "More options", errors, progress and the run button. Long option lists scroll inside the rail, so the run button is always in view beside the files. A tool with no options still has the rail, with just the run button and its hint.
- **Results** keep the same shape: what was made on the left, the report and the next steps in the rail.
- **Below 64rem** it stacks: files, options, run button. On phones the run button rides in a sticky bar at the bottom.
- **Details** follow the workbench: what it does, how it stays private and tips in three columns (one on phones), then the group's other tools in up to three columns.

### Button

- **Variants:** Primary (accent fill), Ink (inverse fill), Default (surface with a hairline), Ghost, Quiet and Danger.
- **States:** hover one step darker on fine pointers only; 2px focus outline; `scale(0.97)` when pressed; disabled uses sunken fill and muted text; loading sets `aria-busy` and keeps the label.
- **Rule:** labels never wrap. Below 640px, primary actions stretch to the full width.

### Drop area

- A dashed hairline box with a small accent icon tile and the line "Nothing is uploaded" close to it. Dragging a file over it turns the border solid accent, tints the box and fills the tile.

### Fields

- 44px tall, 8px radius, `--color-border` edge. Focus shows the outline; an error shows a danger border and the message below, linked with `aria-describedby`.

## Accessibility requirements

- Every text token reaches 4.5:1, and every border and focus token 3:1, on page, surface and sunken, in both themes. `npm test` checks this.
- Every interactive element shows a visible 2px focus outline when reached by keyboard.
- Touch targets are at least 44 × 44px.
- Translucent chrome and floating surfaces use the `--material-*` and `--scrim-blur` tokens. They turn solid under `prefers-reduced-transparency: reduce`, and also gain a strong edge under `prefers-contrast: more`.
- Colour is never the only signal: status text always says what happened.

## Content and tone

- Sentence case everywhere.
- Buttons say what happens ("Compress PDF"), and results echo it ("Compressed").
- Errors say what failed and how to fix it, without apology.

## Anti-patterns

- A second accent, a gradient, a glow or an illustration. One accent marks action and selection; status colours mark state; group hues only label groups.
- Adding a web font. The system font is the design.
- Putting tools in cards with borders and shadows. Use rows.
- Animating keyboard actions, the search palette, or anything that happens many times a minute.
- A fixed-duration curve on something that moves. Use a spring token.
- Blur as decoration. Blur belongs to a material with a job.
- Eyebrow labels above headings, numbered markers on things that are not steps, arrows on every link.

## QA checklist

- [ ] `npm run check` is clean, which includes the token lint.
- [ ] `npm test` passes, which includes the contrast checks for both themes.
- [ ] `npm run test:e2e` passes, covering every tool and the UI checks.
- [ ] No horizontal scroll at 390px wide.
- [ ] Tabbing through the page shows a focus outline on every stop.
- [ ] Screenshots at 1440px and 390px, light and dark.
