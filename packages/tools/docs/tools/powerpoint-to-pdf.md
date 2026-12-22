# PowerPoint to PDF (`powerpoint-to-pdf`)

Convert a .pptx file to a PDF with one page per slide.

**Limits:** Charts, SmartArt and effects are simplified. It can't read .ppt.

**Input:** One file: .pptx.
**Output:** PDF.

## Options

| Option | Values | Default | What it does |
| --- | --- | --- | --- |
| `notes` | `true` or `false` | `false` | Add speaker notes pages. |

## Example

```js
const result = await runTool("powerpoint-to-pdf", "talk.pptx");
```

```sh
npx @c0d3h01/tools powerpoint-to-pdf talk.pptx
```
