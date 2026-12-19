# Design principles: fluid and quiet

How Tools (and any site built from this repo) should look and feel. This is the thinking; [design-system.md](design-system.md) holds the tokens and components that carry it out.

The interface should stop feeling like a computer and start feeling like an extension of the person using it. Two ideas carry that. Quiet: a few strong decisions held everywhere, with the rest stripped back. Fluid: everything responds at once, moves like a physical object, keeps the speed it was given and can be caught and turned around at any moment.

## 1. The job comes first

People arrive with a file and a task. The page's first duty is to get them from "I need to..." to a download in as few taps as possible.

- **Three taps to a result**: pick a tool, drop a file, press the button. Defaults must be good enough that most people never touch an option.
- **The tool list is the hero.** On the home page, tools are a keyboard-driven list near the top, grouped the way people talk ("Images", "Convert", "Secure"), not the way the code is organised.
- **Search everywhere.** `/` opens search from any page. Typing "smaller photo" finds Compress image; keywords in the catalog carry everyday words.
- **Drop anywhere.** Dropping a file on the home page suggests the tools that accept it.
- **No dead ends.** Every result offers the next likely step ("Compress this PDF", "Sign it").

## 2. One bold move per screen

Spend boldness in one place and keep everything around it quiet.

- On the home page the bold move is the headline and the tool list. Nothing else competes: no gradients behind cards, no floating shapes, no animated counters.
- On a tool page the bold move is the drop area. The description, tips and related tools sit back, below the workbench.
- If a new element needs a colour, a shadow and an animation to be noticed, it probably shouldn't be there.

## 3. Type does the talking

- One family for everything, two at most. Hierarchy comes from size, weight and space, not from mixing faces.
- A clear scale with real jumps (12 / 14 / 16 / 20 / 24 / 32 and display sizes). Neighbouring levels that are 1–2 px apart read as mistakes.
- Tracking follows size, never one value for all: a touch open at 12 px, neutral for body text, tighter as headings grow. One formula in `--tracking-optical` does this for every element.
- Leading runs the other way: tight on large headings, near 1.5 for body text, and lines stay under about 70 characters.
- Sentence case everywhere. All caps only for short technical labels, and sparingly.
- Don't highlight one word of a headline in a different colour or style. Let the sentence stand.

## 4. Colour is a budget

- A near-neutral base does most of the work: page, surface, text, headings, lines.
- One accent, ink (the colour of the mark), for the action a person should take next, the focus ring and whatever is selected. If everything is coloured, nothing is.
- Tool marks are ink, like the logo, in both themes. Group colours only label groups (the small dots and chips in search), never a tool's mark, a card, a background or a heading.
- Every text and fill pair meets WCAG 2.2 AA in light and dark themes. The token tests enforce it.
- Dark mode is designed, not inverted: surfaces step up in lightness as they come forward.

## 5. Space is structure

- Use spacing tokens only (4, 8, 12, 16, 24, 32 and up). Consistent gaps are what make a minimal page look intentional rather than empty.
- Group by proximity first, then by lines, and only then by boxes. A card is a last resort, not a default.
- Vary radius with size: small controls get small radii, large surfaces larger ones. One radius on everything looks templated.
- Align to a grid. Left-align text; centre only short, standalone moments.
- Use the whole screen. Every page shares one full-width shell with the header and footer, so nothing jumps between pages. Width goes to the work (the files, the tool list, columns of sections), while each block of text keeps a readable measure.
- A tool page is a workbench: the files fill the main pane and the options sit in a rail beside them with the run button, so the button is always in reach of the files it acts on.

## 6. Motion behaves like a physical object

- **Respond on press, not on release.** Pressing in is immediate (100 ms); letting go springs back.
- **Springs, not timed curves, for anything that moves.** A spring is tuned by damping ratio and response, has no fixed duration and starts from wherever the element is. Critically damped (no bounce) by default; a little bounce only after a gesture carried momentum, or for something physical like a page turning.
- **Interruptible everywhere.** Nothing locks out input while it animates. A closing sheet can be caught mid-way and dragged back.
- **Gestures track 1:1 and hand off their speed.** A drag follows the finger from where it was grabbed, projects where a flick was heading, and the spring that finishes it leaves at the finger's speed so there is no seam. Past an edge it resists rather than stopping dead.
- **Spatial consistency.** Things leave the way they came, and menus grow out of the button that opened them.
- **Frequency decides.** Keyboard actions and the search palette open instantly, with no animation. Nothing moves on its own except progress.
- **Reduced motion means fades, not nothing.** Movement stops; opacity changes stay, and theme and page changes still cross-fade so brightness never jumps.

## 7. Materials show depth

- Chrome and floating surfaces are translucent layers that content passes under: the header, sticky bars, sheets, menus, dialogs and toasts.
- The bigger the surface, the thicker it reads: more opaque, more blur, deeper shadow, and light catching its top edge.
- Never stack one translucent layer on another; legibility goes first.
- Where content meets floating chrome it fades into it (a scroll edge), instead of meeting a hard line.
- Less transparency or more contrast requested: solid surfaces, and with more contrast a visible edge.

## 8. Feedback is multimodal, and rare

- The moments that matter (a finished job, an error, a sheet committing) get a short vibration on phones, fired in the same frame as the screen change.
- Nothing else buzzes. Feedback that fires all the time teaches people to ignore it.

## 9. Words are design

- Name things by what people want: "Remove photo data", not "Strip EXIF".
- A button says exactly what happens ("Compress image"); the result echoes it ("Image compressed").
- Errors say what went wrong and what to do next, in one or two sentences, without apology.
- Trust is stated once, plainly, where it matters: "Nothing is uploaded" next to the drop area.

## 10. Craft you can't see

- Every interactive element has a visible focus ring and a 44 px touch target on phones.
- Layouts hold at 320 px wide with long file names and long translations.
- No layout shift when fonts, previews or results load: reserve the space.
- The interface uses the system font, so nothing waits on a font download; images are sized; the page is usable before scripts finish.

## Things to avoid

- Identical rounded cards with the same soft shadow for every kind of content.
- Gradient washes and glows as decoration. Blur is for materials with a job (chrome, sheets, dialogs), never a background effect.
- Eyebrow labels above every heading, numbered "01 / 02 / 03" markers on things that aren't steps, arrows appended to every link.
- Stock illustrations and 3D blobs. Show the product: real pages, real tools.
- Pop-ups, cookie walls, newsletter prompts and anything that stands between a person and their file.

## Checklist before shipping a visual change

1. Can a first-time visitor reach a download in three taps?
2. Is there exactly one bold element on each screen you touched?
3. Does it pass `npm run check` (tokens) and the contrast tests?
4. Screenshots at 1440 px and 390 px, light and dark, with nothing overflowing.
5. Keyboard only: can you reach and operate everything, with focus always visible?
6. Reduced motion on: does it still make sense, with fades in place of movement?
7. Grab every moving thing mid-way: can you catch and reverse it?
