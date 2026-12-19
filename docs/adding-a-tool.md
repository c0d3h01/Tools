# Adding a tool

A tool is three things: a catalog entry, an implementation and tests. Most tools need no UI code, because the form is generated from the catalog.

## 1. Decide where it belongs

Pick the group a person would look in first, not the one that matches the code:

| Group | Holds |
| --- | --- |
| Organize | Changing which pages there are and in what order |
| Edit | Writing on pages: numbers, stamps, forms, details |
| Convert | Changing a file from one format to another |
| Images | Working on pictures themselves |
| Optimize | Making a PDF smaller, sturdier or searchable |
| Secure | Locking, unlocking, redacting, comparing |
| Files & data | Any file: checksums, archives, encodings, data formats, QR codes |

If a tool fits two, choose the one whose name a non-technical person would say out loud ("I need to make this photo smaller" → Images).

## 2. Add the catalog entry

In `src/catalog/tools.ts`, add a `tool({...})` in its group's section:

```ts
tool({
  id: "grayscale-pdf",              // URL: /tools/grayscale-pdf/
  name: "Grayscale PDF",            // Title case, what it does
  short: "Grayscale",               // Fits in a chip
  group: "optimize",
  icon: "image",                    // A name from src/components/icons.ts (search results for pages); the tool also needs a mark in src/components/marks.ts
  tagline: "Print-ready black and white.",
  description: "One or two plain sentences: what goes in, what comes out.",
  how: "One sentence on how the browser does it, for the curious.",
  accept: PDF_ACCEPT,
  keywords: ["black and white", "monochrome", "print"],
  fields: [
    { key: "pages", label: "Pages", type: "pages", default: "", width: "full" },
  ],
  outputs: ["Greyscale PDF"],
}),
```

Field guidance:

- Show at most three fields by default. Put the rest behind `advanced: true`.
- Use `segment` for two to four short choices, `cards` when each choice needs a hint, `select` for longer lists.
- Use `when` to hide fields that don't apply.
- For tools that take any file, set `accept: ""`. To let people paste instead of picking a file, set `allowNoInput: true` and add a `textarea` field with the key `text`; a tool that never takes a file (such as the QR code maker) also sets `minFiles: 0, maxFiles: 0`, which hides the drop area.
- Long values people paste elsewhere (a checksum, Base64, an HTML snippet) go in the report with `copy: true`, which shows them in monospace with a Copy button.
- Every default should produce a good result with no changes. Most people press the button straight away.

## 3. Write the implementation

Put it in the matching file in `src/engine/tools/` and export a `ToolRun`:

```ts
export const grayscalePdf: ToolRun = async ([f], options, ctx) => {
  const doc = await openPdf(f!, options.password);
  // ...
  for (const [i, page] of pages.entries()) {
    throwIfAborted(ctx.signal);
    ctx.progress({ value: i / pages.length, label: `Page ${i + 1} of ${pages.length}` });
    // ...
  }
  return {
    files: [file(named(f!.name, "grayscale", "pdf"), await savePdf(doc), "pdf")],
    report: [{ label: "Pages", value: String(pages.length) }],
  };
};
```

Then register it in `src/engine/registry.ts`: `WORKER_TOOLS` if it only needs Tools' Rust core, pdf-lib, qpdf or OffscreenCanvas; `MAIN_TOOLS` if it needs pdf.js text, `DOMParser` or the network. Drawing PDF pages (`pdf/draw.ts`) works in the worker.

Rules:

- Throw `invalid("...")` or `new ToolError(code, "...")` with a sentence that tells the person what to do.
- Use `bundle(outputs, zipName)` when there can be several files.
- Name outputs with `named(input, "suffix", ext)` so downloads read well.
- Never send file contents anywhere. If a tool must, set `runtime: "cloud"` and update `src/pages/privacy.md` and the README table.

## 4. Test it

- Pull the logic into pure functions and test them in `tests/unit/<area>.test.ts`.
- Add a case to `cases()` in `tests/e2e/run.mjs`, then run `node tests/e2e/run.mjs grayscale-pdf` after `npx astro build`.
- Open the tool page at phone width and check the form reads well.

## 5. Update the docs

Add the tool to the README's table. If it changes how the engine works, add a line to [architecture.md](architecture.md).
