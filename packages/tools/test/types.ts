/* Compiled, not run: the published types must accept right calls and refuse wrong ones. */
import { ToolError, findTools, getTool, optionsSchema, runTool, saveFiles, type ToolId } from "@c0d3h01/tools";
import { configure, warmTool } from "@c0d3h01/tools/browser";

const result = await runTool("rotate", "in.pdf", { angle: 90, pages: [1, 2] }, { onProgress: (p) => console.log(p.label) });
const paths: string[] = await saveFiles(result, "out");
await runTool("merge", ["a.pdf", new Blob([])]);
await runTool("watermark", "a.pdf", { kind: "image", image: "logo.png" });
await runTool("fill-form", "form.pdf", { values: { name: "Ada", agree: true } });
new Blob([result.files[0]!.bytes]);
configure({ engine: "/engine/" });
await warmTool("ocr");
const schema = optionsSchema(getTool("ocr")!);
const id: ToolId = findTools("smaller pdf")[0]!.id;
console.log(paths, schema, id, new ToolError("empty", "Nothing here.").code);

// @ts-expect-error there is no such tool
await runTool("rotat", "in.pdf");
// @ts-expect-error 45 is not a choice
await runTool("rotate", "in.pdf", { angle: 45 });
// @ts-expect-error pages is needed
await runTool("remove-pages", "in.pdf");
// @ts-expect-error there is no such option
await runTool("rotate", "in.pdf", { degrees: 90 });
