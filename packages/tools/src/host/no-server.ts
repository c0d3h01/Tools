import { ToolError } from "../../../../src/engine/errors";

/* Stands in for src/engine/api.ts, the only module that talks to a server, so the package can't. */
export function post(): Promise<Response> {
  throw new ToolError("unsupported", "This package never sends anything to a server. Pass the HTML as a file instead.");
}
