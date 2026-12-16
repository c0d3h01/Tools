import { Hono } from "hono";
import { version } from "../package.json";
import { type AppEnv, GuardError, fail, num, oneOf, originGuard, publicURL, rateLimit, readJSON, str } from "./guard";

// Tools' only server code. Static pages and every PDF operation are
// handled by the browser; this Worker exists for the one thing a browser
// cannot do alone: render a remote web page.

const app = new Hono<AppEnv>().basePath("/api");

app.use("*", originGuard);

app.options("*", (c) => {
  c.header("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
  c.header("Access-Control-Allow-Headers", "Content-Type");
  c.header("Access-Control-Max-Age", "86400");
  return c.body(null, 204);
});

app.get("/health", (c) =>
  c.json({
    ok: true,
    service: "tools",
    version,
    features: {
      urlCapture: Boolean(c.env.BROWSER),
    },
  }),
);

app.post("/render/pdf", rateLimit((e) => e.RENDER_LIMITER, "render"), async (c) => {
  const body = (await readJSON(c.req.raw, 4 * 1024 * 1024)) as Record<string, unknown>;
  const rawURL = str(body.url, 2048).trim();
  const html = str(body.html, 4 * 1024 * 1024);
  if (!rawURL && !html) return fail(c, 400, "input", "Provide a web address or an HTML document.");
  let target: { url: string } | { html: string };
  if (rawURL) {
    const url = publicURL(rawURL);
    if (!url) return fail(c, 400, "url", "Use a public http:// or https:// address.");
    target = { url: url.toString() };
  } else {
    target = { html };
  }
  const margin = `${num(body.margin, 0, 50, 12)}mm`;
  const response = await c.env.BROWSER.quickAction("pdf", {
    ...target,
    gotoOptions: { waitUntil: "networkidle2", timeout: 30_000 },
    pdfOptions: {
      format: oneOf(body.paper, ["a4", "letter", "a3", "a5"] as const, "a4"),
      landscape: body.landscape === true,
      printBackground: body.background !== false,
      scale: num(body.scale, 0.5, 2, 1),
      margin: { top: margin, right: margin, bottom: margin, left: margin },
      outline: true,
      tagged: true,
    },
  });
  if (!response.ok) {
    return fail(c, 502, "render_failed", "The page could not be rendered. Check that it is public and loads in a browser.");
  }
  return new Response(response.body, {
    headers: {
      "Content-Type": "application/pdf",
      "Cache-Control": "no-store",
      ...(c.res.headers.get("Access-Control-Allow-Origin")
        ? { "Access-Control-Allow-Origin": c.res.headers.get("Access-Control-Allow-Origin")!, Vary: "Origin" }
        : {}),
    },
  });
});

app.notFound((c) => fail(c, 404, "not_found", "No such API route."));

app.onError((error, c) => {
  if (error instanceof GuardError) return fail(c, error.status, error.code, error.message);
  console.error(JSON.stringify({ level: "error", path: c.req.path, message: error.message }));
  return fail(c, 503, "unavailable", "The service is busy. Try again shortly.");
});

export default {
  fetch: app.fetch,
} satisfies ExportedHandler<Env>;
