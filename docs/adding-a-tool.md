# Adding a tool

A tool is a catalog entry, an implementation and tests. Most tools need no UI code, because the form is generated from the catalog.

## 1. Pick the group

Choose the group a person would look in first, not the one that matches the code:

| Group | Holds |
| --- | --- |
| Organize | Changing which pages there are and in what order |
| Edit | Writing on pages: numbers, stamps, forms, details |
| Convert | Changing a file from one format to another |
| Images | Working on pictures themselves |
| Optimize | Making a PDF smaller, sturdier or searchable |
| Secure | Locking, unlocking, redacting, comparing |
| Files & data | Any file: checksums, archives, encodings, data formats, QR codes |

If two fit, go by how a non-technical person would say it: "I need to make this photo smaller" is Images.

## 2. Add the catalog entry

In `src/catalog/tools.ts`, add a `tool({...})` in its group's section:

```ts
tool({
  id: "grayscale-pdf",              // URL: /tools/grayscale-pdf/
  name: "Grayscale PDF",            // What it does
  short: "Grayscale",               // Extra words for search
  group: "optimize",
  tagline: "Print-ready black and white.",
  description: "One or two plain sentences: what goes in, what comes out.",
  how: "One sentence on how the browser does it, for the curious.",
  accept: PDF_ACCEPT,
  keywords: ["black and white", "monochrome", "print"],
  fields: [pages(), password],
  outputs: ["Grayscale PDF"],
}),
```

Fields:

- Every default should give a good result, because most people press the button straight away.
- Show at most three fields. Put the rest behind `advanced: true`, and use `when` to hide fields that don't apply.
- Use `segment` for two to four short choices, `cards` when each choice needs a hint and `select` for longer lists.
- `accept: ""` takes any file. To let people paste instead, set `allowNoInput: true` and add a `textarea` field with the key `text`. A tool that never takes a file also sets `minFiles: 0, maxFiles: 0`, which hides the drop area.
- Put long values that people paste elsewhere, such as a checksum, in the report with `copy: true`.

## 3. Write the implementation

Export a `ToolRun` from the matching file in `src/engine/tools/`:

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

Register it in `src/engine/registry.ts`. Use `WORKER_TOOLS`, unless it needs pdf.js text, `DOMParser` or the network; those go in `MAIN_TOOLS`. Drawing PDF pages (`pdf/draw.ts`) works in the worker.

Name outputs with `named(input, "suffix", ext)` so downloads read well. The rules on privacy, errors, progress and `bundle()` are in [AGENTS.md](../AGENTS.md#rules).

## 4. Test it

- Pull the logic into pure functions and test them in `tests/unit/<area>.test.ts`.
- Add a case to `cases()` in `tests/e2e/run.mjs`, then run `npx astro build && node tests/e2e/run.mjs grayscale-pdf`.
- Open the tool page at phone width and check that the form reads well.

## 5. Add it to the package

The npm package picks the tool up from the catalog. It also needs:

- an entry in `packages/tools/src/choosing.ts`: what the tool is for, and what it can't do. AI agents choose by it, so be exact.
- options for an example in `EXAMPLES` in `packages/tools/src/guides.ts`, if it has a required option.
- a check in `packages/tools/test/tools.mjs`.
- its values in `EXTRAS` in `packages/tools/src/catalog.ts`, if an editor sets an option that isn't a form field.

Then run `npm run sdk:build`, commit the guides it writes to `packages/tools/docs`, and run `npm run sdk:test`.

## 6. Update the README

Add the tool to the table in the README and correct the tool counts there and in `AGENTS.md`.

To rename or retire a tool, also redirect its old address in `public/_redirects`.
