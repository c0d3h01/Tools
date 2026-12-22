# Fill PDF form (`fill-form`)

Fill the fields of a PDF form by name.

**Limits:** Run `export-form` first to get the exact field names and choices. It can't fill a form that is only drawn on the page.

**Input:** One file: .pdf.
**Output:** Filled PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `flatten` | `true` or `false` | `false` | Lock the values (flatten the form). |
| `password` | text | none | Password that opens the PDF, if it is encrypted. |
| `values` | `Record<string, string \| boolean \| string[]>` | **required** | Field name to value: text, true or false for a checkbox, one of the choices for a radio group or dropdown, or a list of choices for a list. `export-form` gives the names. |

## Example

```js
const result = await runTool("fill-form", "form.pdf", { values: { name: "Ada Lovelace", agree: true } });
```

```sh
npx @c0d3h01/tools fill-form form.pdf --values '{"name":"Ada Lovelace","agree":true}'
```
