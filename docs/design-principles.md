# Design principles

How Tools should look and behave, and how to decide when no rule covers a case. [design-system.md](design-system.md) holds the tokens and components.

People arrive with a file and a job. Everything on the page either helps them finish it or gets out of the way.

## 1. The list is the home page

Every tool is on the first desktop screen, by name. There is one way to find a tool: narrow that list, by typing or by choosing a file. Don't add a second menu, a "popular" row or a featured tool.

## 2. Words before pictures

A name says what a tool does faster than an icon. Use an icon only for an action everybody knows (search, close, move up, the theme), and give it an accessible name.

## 3. Say it once

One heading, one main button and one note about privacy on each screen. If two elements say the same thing, remove one.

## 4. Space groups things

Use distance first and a thin line between rows second. A border belongs to something you can act on: a field, a button, the drop area, a dialog. No cards, tinted panels, shadows, gradients or blur.

## 5. Ink is the only accent

The main action, focus and the chosen item are ink. Green, amber and red mean success, caution and error, always with words.

## 6. Nothing moves without a reason

Only the switch and the progress bar move. Pages, dialogs, lists and results appear at once, because these are used many times a day and waiting for an animation is waiting.

## 7. Fast is part of the design

- Use the system font. Don't add a web font or a decorative image.
- A page that needs no Svelte ships none. Small behaviour goes in a script in the Astro component.
- Send the browser only the fields a page uses, never the whole catalog.
- Reserve space for anything that arrives late, so nothing shifts.

## 8. Plain, true words

- Name things by what people want: "Remove photo data", not "Strip EXIF".
- A button says what happens ("Compress image").
- An error says what went wrong and what to do next, without apology.
- "Nothing is uploaded" appears only where it is always true. A tool that can send something says what and when.

## 9. Everybody can use it

- Everything works by keyboard, with a visible focus outline.
- Touch targets are 44px high on touch screens.
- Layouts hold at 320px wide with long file names.
- The tool list works before scripts load.
