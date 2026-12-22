# Design principles: fluid and quiet

How Tools should look and feel, and how to decide when no rule covers a case. [design-system.md](design-system.md) holds the tokens and components that carry it out.

The interface should feel like an extension of the person using it. Quiet: a few strong decisions held everywhere, with the rest stripped back. Fluid: everything responds at once, moves like a physical object and can be caught and turned around at any moment.

## 1. The job comes first

People arrive with a file and a task. Get them from "I need to..." to a download in as few taps as possible.

- **Three taps to a result:** pick a tool, drop a file, press the button. Defaults are good enough that most people never touch an option.
- **The tool list is the hero.** It sits near the top of the home page, grouped the way people talk, not the way the code is organised.
- **Search and drop anywhere.** `/` opens search from any page, and catalog keywords carry everyday words. A file dropped on the home page suggests the tools that accept it.
- **No dead ends.** Every result offers the next likely step ("Compress this PDF").

## 2. One bold move per screen

Spend boldness in one place and keep everything around it quiet. On the home page it's the headline and the tool list; on a tool page it's the drop area. If a new element needs a colour, a shadow and an animation to be noticed, it probably shouldn't be there.

## 3. Type does the talking

- Hierarchy comes from size, weight and space, not from mixing typefaces. Neighbouring sizes 1–2px apart read as mistakes.
- Large headings are set tight; body text gets a line height near 1.5 and lines under about 70 characters.
- Don't highlight one word of a headline in a different colour or style.

## 4. Colour is a budget

- A near-neutral base does most of the work. One accent, ink, marks the next action, the focus ring and whatever is selected. If everything is coloured, nothing is.
- Dark mode is designed, not inverted: surfaces step up in lightness as they come forward.

## 5. Space is structure

- Group by proximity first, then by lines, and only then by boxes. A card is a last resort.
- Radius grows with size. One radius on everything looks templated.
- Left-align text; centre only short, standalone moments.
- Use the whole screen. Width goes to the work (files, the tool list, columns of sections), while each block of text keeps a readable measure.
- A tool page is a workbench: files fill the main pane, and the options and run button stay in reach beside them.

## 6. Motion behaves like a physical object

- **Respond on press, not on release.** Pressing in is immediate; letting go springs back.
- **Springs for anything that moves.** No bounce by default; a little only after a gesture carried momentum, or for something physical like a page turning.
- **Interruptible everywhere.** Nothing locks out input while it animates.
- **Gestures track 1:1 and hand off their speed.** The spring that finishes a drag leaves at the finger's speed. Past an edge, a drag resists instead of stopping dead.
- **Things leave the way they came,** and menus grow out of the button that opened them.
- **Frequent actions don't animate.** Keyboard actions and the search palette are instant.
- **Reduced motion means fades, not nothing.** Movement stops; opacity changes stay.

## 7. Materials show depth

- Header, sticky bars, sheets, menus, dialogs and toasts are translucent layers that content passes under. The bigger the surface, the more opaque it is and the deeper its shadow.
- Never stack one translucent layer on another; legibility suffers first.
- Content fades into floating chrome instead of meeting a hard line.

## 8. Haptics are rare

A finished job, an error and a sheet committing get a short vibration, in the same frame as the screen change. Nothing else does, because constant feedback teaches people to ignore it.

## 9. Words are design

- Name things by what people want: "Remove photo data", not "Strip EXIF".
- A button says exactly what happens ("Compress image"); the result echoes it ("Image compressed").
- Errors say what went wrong and what to do next, in one or two sentences, without apology.
- State trust once, plainly, where it matters: "Nothing is uploaded" next to the drop area.

## 10. Craft you can't see

- Layouts hold at 320px wide with long file names and long translations.
- Reserve space for previews and results, so nothing shifts when they load.
- The page is usable before scripts finish.

## Things to avoid

- Identical rounded cards with the same soft shadow for every kind of content.
- Gradient washes, glows and background blur as decoration.
- Eyebrow labels above headings, numbered "01 / 02 / 03" markers on things that aren't steps, arrows appended to every link.
- Stock illustrations and 3D blobs. Show real pages and real tools.
- Pop-ups, cookie walls, newsletter prompts and anything else that stands between a person and their file.
