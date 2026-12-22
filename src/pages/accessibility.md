---
layout: ../layouts/Legal.astro
title: Accessibility statement
description: How Tools works towards WCAG 2.2 AA, the known limitations, and how to tell us about a barrier.
summary: Tools should work for everyone, whatever device, browser or assistive technology you use. This statement covers what we've done, where we fall short, and how to tell us about a problem.
---

## Our target

We aim to meet the [Web Content Accessibility Guidelines (WCAG) 2.2](https://www.w3.org/TR/WCAG22/) at level AA across the website and every tool. This statement is based on our own testing. It hasn't been audited by an independent third party.

## What we do

- **Keyboard.** Every control can be reached and used with a keyboard, and focus is always visible. Press <kbd>/</kbd> or <kbd>Ctrl</kbd> <kbd>K</kbd> to search the tools. Menus and dialogs close with <kbd>Esc</kbd> and return focus to where you were. A "Skip to content" link is the first thing on every page.
- **Screen readers.** Pages use landmarks and a logical heading order. Controls have accessible names, and progress, results and errors are announced through live regions.
- **Colour and contrast.** Text and controls meet WCAG AA contrast in both the light and dark themes. Automated tests check every text and background pair before each release. Colour is never the only way information is shown.
- **Text and zoom.** Text uses relative sizes and can be zoomed to 200% without loss of content. Layouts reflow down to a 320-pixel-wide screen without scrolling sideways, except in the document viewer, where a wide page can scroll.
- **Touch.** Touch targets are at least 24 by 24 pixels, and most are 40 pixels or more. Nothing requires a complex gesture: every drag action, such as reordering files, also has buttons.
- **Motion.** If you ask your system for reduced motion, animations and smooth scrolling are turned off.
- **Theme.** Tools follows your system's light or dark setting, and you can change it with the theme button.

## Known limitations

- **PDFs you create aren't tagged.** Files made by Tools don't include the tag structure that screen readers use to read PDFs. Text in them can still be selected and read aloud, except on pages rebuilt as images by redaction or flattening.
- **Page previews.** Result previews are images. They're labelled with the file name, not the page's content.
- **Scanned documents.** A scanned PDF is a set of images until you run OCR on it. OCR results can contain errors, so check important text.

We're working on these. If one of them stops you from doing something, please tell us, as it helps us decide what to fix first.

## How we test

Automated tests run on every change. They check colour contrast for every text and background pair, and check that every control on our main pages can be reached and clicked at phone, tablet and desktop screen sizes. We also check keyboard-only use and browser zoom by hand. We haven't yet done a full review with screen readers such as NVDA, JAWS or VoiceOver. Reports from people who use them are especially welcome.

## Tell us about a barrier

If something on Tools doesn't work for you, [open an issue on GitHub](https://github.com/c0d3h01/tools/issues/new/choose) and choose "Accessibility problem". Tell us:

- the page or tool, and what you were trying to do;
- the device, browser and any assistive technology you use;
- what happened.

We aim to reply within 5 working days. Please don't attach a document that contains personal information. Describe the problem instead, or make a test file that shows it.

If you aren't happy with our response, you may be able to contact the body that enforces accessibility law where you live.
