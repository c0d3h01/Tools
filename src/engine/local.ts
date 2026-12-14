import { defaultOptions, TOOLS } from "../catalog/tools";
import { runTool } from "./client";
import { invalid } from "./errors";
import type { InputFile, ToolOptions, ToolResult } from "./types";

export async function runLocal(id: string, files: InputFile[], options: ToolOptions = {}, assets: Record<string, InputFile> = {}, signal?: AbortSignal): Promise<ToolResult> {
  const tool = TOOLS.find(t => t.id === id);
  if (!tool) throw invalid("Choose a tool from the catalog.");
  if ((!tool.allowNoInput && files.length < tool.minFiles) || files.length > tool.maxFiles)
    throw invalid(`Check the file count for ${tool.name}.`);
  if (tool.special === "chat") {
    const {indexPdf, ask} = await import("./tools/ai");
    const question = String(options.question ?? "").trim();
    if (!question) throw invalid("Provide a question.");
    const index = await indexPdf(files[0]!, String(options.password ?? ""));
    const result: ToolResult = {files: [], text: ""};
    for await (const part of ask(index, question, signal)) {
      if (part.sources) result.data = {pages: part.sources};
      if (part.token) result.text += part.token;
    }
    return result;
  }
  return runTool(id, files, {...defaultOptions(tool), ...options}, {assets,signal});
}
