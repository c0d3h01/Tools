import { ToolError } from "./errors";

/*
 * Client for the Tools Worker API (same origin, /api/*). Only web capture
 * goes over the network; files themselves never do.
 */

async function failure(res: Response): Promise<never> {
  let message = "";
  try {
    const body = (await res.json()) as { error?: { message?: string } };
    message = body.error?.message ?? "";
  } catch {
    // not JSON
  }
  if (res.status === 429) throw new ToolError("rate_limited", message || "Too many requests right now. Wait a minute and try again.");
  if (res.status === 413) throw new ToolError("too_large", message || "That is too much text for one request.");
  if (res.status === 404 || res.status === 501 || res.status === 503) {
    throw new ToolError("network", message || "This feature is not available on this deployment.");
  }
  throw new ToolError("network", message || `The service answered with an error (${res.status}).`);
}

export async function post(path: string, body: unknown, signal?: AbortSignal): Promise<Response> {
  let res: Response;
  try {
    res = await fetch(`/api${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal,
    });
  } catch (e) {
    if ((e as Error)?.name === "AbortError") throw new ToolError("cancelled", "Cancelled.");
    throw new ToolError("network", "Could not reach the Tools service. Check your connection.");
  }
  if (!res.ok) await failure(res);
  return res;
}

interface Health {
  ok: boolean;
  features: { urlCapture: boolean };
}

export async function health(signal?: AbortSignal): Promise<Health | null> {
  try {
    const res = await fetch(`/api/health`, { signal, cache: "no-store" });
    return res.ok ? ((await res.json()) as Health) : null;
  } catch {
    return null;
  }
}
