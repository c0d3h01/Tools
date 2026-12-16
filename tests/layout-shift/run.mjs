// Layout-shift harness: loads every page of the built site on a slow, cold
// connection at a phone and a desktop width, records each layout shift with
// the Layout Instability API, outlines what moved in a video, then drives
// the main flows and records the shifts they cause.
//
//   npx astro build && npx astro preview --port 4321
//   node tests/layout-shift/run.mjs before            every page and flow
//   node tests/layout-shift/run.mjs after merge home  only matching labels
//
// Output: out/layout-shift/<label>/report.md, shifts.json and one .webm per
// page and width. Compare two labels with tests/layout-shift/compare.sh.
import { mkdir, readdir, rename, rm, stat, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const root = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const BASE = process.env.BASE_URL ?? "http://localhost:4321";
const [label = "run", ...only] = process.argv.slice(2);
const OUT = join(root, "out", "layout-shift", label);
const CONCURRENCY = Number(process.env.CONCURRENCY ?? 3);
const data = (f) => join(root, "testdata", f);

const WIDTHS = {
  mobile: { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 1, cpu: 4 },
  desktop: { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, cpu: 1 },
};

// DevTools' Slow 4G preset, in bytes per second.
const SLOW_4G = {
  offline: false,
  latency: 562.5,
  downloadThroughput: (1.6 * 1024 * 1024 * 0.9) / 8,
  uploadThroughput: (750 * 1024 * 0.9) / 8,
};

/* ---------------------------------------------------------------- observer */

// Runs before any page script. Names elements by tag, id, classes and
// data-testid only: page text is content, never part of the report.
function observer() {
  window.__shifts = [];
  window.__phase = "load";
  window.__lastInput = -Infinity;
  for (const type of ["pointerdown", "keydown"]) {
    addEventListener(type, () => (window.__lastInput = performance.now()), { capture: true });
  }
  const name = (el) => {
    if (!el || el.nodeType !== 1) return "";
    let s = el.tagName.toLowerCase();
    if (el.id) s += "#" + el.id;
    const cls = typeof el.className === "string" ? el.className.trim().split(/\s+/).filter(Boolean).slice(0, 3) : [];
    if (cls.length) s += "." + cls.join(".");
    const tid = el.getAttribute("data-testid");
    if (tid) s += `[data-testid="${tid}"]`;
    return s;
  };
  const selectorPath = (node) => {
    let el = node && node.nodeType === 1 ? node : node?.parentElement;
    const parts = [];
    for (let i = 0; el && i < 3; i++, el = el.parentElement) parts.unshift(name(el));
    return parts.join(" > ");
  };
  const rect = (r) => ({ x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.width), h: Math.round(r.height) });
  const flash = (r) => {
    if (!document.body || !r.width || !r.height) return;
    const d = document.createElement("div");
    d.setAttribute("aria-hidden", "true");
    d.style.cssText = `position:fixed;left:${r.x}px;top:${r.y}px;width:${r.width}px;height:${r.height}px;outline:3px solid red;outline-offset:-3px;pointer-events:none;z-index:2147483647;transition:opacity .3s linear`;
    document.body.appendChild(d);
    setTimeout(() => (d.style.opacity = "0"), 800);
    setTimeout(() => d.remove(), 1200);
  };
  new PerformanceObserver((list) => {
    for (const e of list.getEntries()) {
      window.__shifts.push({
        t: Math.round(e.startTime),
        value: e.value,
        phase: window.__phase,
        // Chrome's hadRecentInput is also true after a mobile-emulated
        // navigation, so the harness tracks the inputs it sends itself.
        afterInput: e.startTime - window.__lastInput < 500,
        hadRecentInput: e.hadRecentInput,
        sources: e.sources.map((s) => ({
          node: selectorPath(s.node),
          interactive: !!(s.node?.nodeType === 1 ? s.node : s.node?.parentElement)?.closest(
            "a, button, input, select, textarea, summary, label, [role=button], [role=tab]",
          ),
          from: rect(s.previousRect),
          to: rect(s.currentRect),
        })),
      });
      e.sources.forEach((s) => flash(s.currentRect));
    }
  }).observe({ type: "layout-shift", buffered: true });
}

/* ------------------------------------------------------------------ routes */

async function routes() {
  const dist = join(root, "dist");
  const list = ["/"];
  for (const dir of (await readdir(dist)).sort()) {
    if (dir === "tools" || dir === "vendor" || dir === "_assets") continue;
    if ((await stat(join(dist, dir))).isDirectory()) list.push(`/${dir}/`);
  }
  list.push("/tools/");
  for (const dir of (await readdir(join(dist, "tools"))).sort()) {
    if ((await stat(join(dist, "tools", dir))).isDirectory()) list.push(`/tools/${dir}/`);
  }
  list.push("/404.html");
  return list.map((path) => ({ name: path === "/" ? "home" : path.replace(/^\/|\/$/g, "").replace(/[/.]/g, "-"), path }));
}

/* ------------------------------------------------------------------- flows */

const pick = (page) => page.locator(".dropzone input[type=file]").first();
const submit = (page) => page.locator(".runner > form button[type=submit]").click();
const outcome = (page) =>
  page.locator("#results-title, .notice--danger, .field__error, [role=alert]").first().waitFor({ timeout: 120_000 });

// Each flow starts on a loaded page and drives what people do there.
const FLOWS = [
  { name: "flow-search", path: "/", steps: async (page) => {
    await page.keyboard.press("/");
    await page.waitForTimeout(800);
    await page.keyboard.type("compress", { delay: 80 });
    await page.waitForTimeout(800);
    await page.keyboard.press("Escape");
  } },
  { name: "flow-quickdrop", path: "/", steps: async (page) => {
    await pick(page).setInputFiles(data("sample.pdf"));
  } },
  { name: "flow-faq", path: "/", steps: async (page) => {
    await page.locator(".faq__item summary").first().click();
  } },
  { name: "flow-drawer", path: "/tools/merge/", steps: async (page) => {
    await page.locator("header").getByRole("button", { name: /^Tools/ }).first().click();
    await page.waitForTimeout(1000);
    await page.keyboard.press("Escape");
  } },
  { name: "flow-theme", path: "/about/", steps: async (page) => {
    await page.locator("header .theme-toggle, header [aria-label*=theme i]").first().click();
  } },
  { name: "flow-compress-image", path: "/tools/compress-image/", steps: async (page) => {
    await pick(page).setInputFiles(data("sample-image.png"));
    await page.waitForTimeout(1500);
    await submit(page);
    await outcome(page);
  } },
  { name: "flow-merge", path: "/tools/merge/", steps: async (page) => {
    await pick(page).setInputFiles([data("sample.pdf"), data("form.pdf")]);
    await page.waitForTimeout(1500);
    await submit(page);
    await outcome(page);
  } },
  { name: "flow-protect-error", path: "/tools/protect/", steps: async (page) => {
    await pick(page).setInputFiles(data("sample.pdf"));
    await page.waitForTimeout(1500);
    await submit(page);
    await page.waitForTimeout(1500);
  } },
  { name: "flow-hash-copy", path: "/tools/hash-file/", steps: async (page) => {
    await pick(page).setInputFiles(data("sample.pdf"));
    await page.waitForTimeout(1500);
    await submit(page);
    await outcome(page);
    const copy = page.getByRole("button", { name: /copy/i }).first();
    if (await copy.count()) await copy.click();
  } },
  { name: "flow-pdf-to-jpg", path: "/tools/pdf-to-jpg/", steps: async (page) => {
    await pick(page).setInputFiles(data("sample.pdf"));
    await page.waitForTimeout(1500);
    await submit(page);
    await outcome(page);
  } },
];

/* --------------------------------------------------------------------- run */

async function measure(browser, job, widthName) {
  const w = WIDTHS[widthName];
  const videoDir = join(OUT, ".video", `${job.name}-${widthName}`);
  const context = await browser.newContext({
    viewport: w.viewport,
    isMobile: w.isMobile,
    hasTouch: w.hasTouch,
    deviceScaleFactor: w.deviceScaleFactor,
    recordVideo: { dir: videoDir, size: w.viewport },
  });
  await context.addInitScript(observer);
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send("Network.enable");
  await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
  await cdp.send("Network.emulateNetworkConditions", SLOW_4G);
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: w.cpu });

  let error = null;
  try {
    await page.goto(BASE + job.path, { waitUntil: "load", timeout: 120_000 });
    await page.waitForLoadState("networkidle", { timeout: 60_000 }).catch(() => {});
    await page.waitForTimeout(3000);
    if (job.steps) {
      await page.evaluate(() => (window.__phase = "flow"));
      await job.steps(page, widthName);
      await page.waitForLoadState("networkidle", { timeout: 60_000 }).catch(() => {});
      await page.waitForTimeout(3000);
    }
  } catch (e) {
    error = String(e.message ?? e).split("\n")[0];
  }
  const shifts = await page.evaluate(() => window.__shifts).catch(() => []);
  const video = page.video();
  await context.close();
  const file = join(OUT, `${job.name}-${widthName}.webm`);
  if (video) await rename(await video.path(), file).catch(() => {});
  await rm(videoDir, { recursive: true, force: true });
  return { name: job.name, path: job.path, width: widthName, shifts, error, video: file };
}

// Chrome's CLS on load: the largest session window of shifts, gaps under 1s,
// windows at most 5s long. No input is sent while loading.
function cls(shifts) {
  let best = 0, cur = 0, start = -Infinity, last = -Infinity;
  for (const s of shifts.filter((s) => s.phase === "load")) {
    if (s.t - last > 1000 || s.t - start > 5000) { cur = 0; start = s.t; }
    cur += s.value;
    last = s.t;
    best = Math.max(best, cur);
  }
  return best;
}

const fmtRect = (r) => `${r.x},${r.y} ${r.w}×${r.h}`;

function report(results) {
  const rows = results.map((r) => {
    const load = r.shifts.filter((s) => s.phase === "load");
    const flow = r.shifts.filter((s) => s.phase === "flow");
    const interactive = r.shifts.filter((s) => s.sources.some((x) => x.interactive)).length;
    const after = r.shifts.filter((s) => s.afterInput).length;
    return `| ${r.name} | ${r.width} | ${cls(r.shifts).toFixed(4)} | ${load.length} | ${flow.length} | ${interactive} | ${after} | ${r.error ? "⚠ " + r.error.replace(/\|/g, "/") : ""} |`;
  });
  const detail = results
    .filter((r) => r.shifts.length)
    .map((r) => {
      const lines = r.shifts.map((s) => {
        const src = s.sources
          .map((x) => `    - \`${x.node}\`${x.interactive ? " **(interactive)**" : ""}: ${fmtRect(x.from)} → ${fmtRect(x.to)}`)
          .join("\n");
        return `- ${s.t} ms · ${s.phase} · score ${s.value.toFixed(4)}${s.afterInput ? " · after input" : ""}\n${src}`;
      });
      return `### ${r.name} (${r.width})\n\n${lines.join("\n")}`;
    });
  const total = results.reduce((n, r) => n + r.shifts.length, 0);
  return `# Layout shift report: ${label}\n\nSlow 4G (562.5 ms, 1.6 Mbps down), cache disabled, CPU ×4 on mobile. Phone 390×844, desktop 1440×900. ${results.length} runs, ${total} shifts.\n\n| Page | Width | CLS (load) | Load shifts | Flow shifts | Moved interactive | After input | Error |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n${rows.join("\n")}\n\n## Every shift\n\n${detail.join("\n\n")}\n`;
}

async function main() {
  await mkdir(OUT, { recursive: true });
  let jobs = [...(await routes()), ...FLOWS];
  if (only.length) jobs = jobs.filter((j) => only.some((o) => j.name.includes(o)));
  const queue = jobs.flatMap((j) => Object.keys(WIDTHS).map((w) => [j, w]));
  const browser = await chromium.launch();
  const results = [];
  let done = 0;
  await Promise.all(
    Array.from({ length: CONCURRENCY }, async () => {
      while (queue.length) {
        const [job, w] = queue.shift();
        const r = await measure(browser, job, w);
        results.push(r);
        done++;
        const score = cls(r.shifts);
        console.log(`${String(done).padStart(3)}/${jobs.length * 2} ${r.name} ${w}: ${r.shifts.length} shifts, CLS ${score.toFixed(4)}${r.error ? " ⚠ " + r.error : ""}`);
      }
    }),
  );
  await browser.close();
  const order = (r) => jobs.findIndex((j) => j.name === r.name) * 2 + (r.width === "mobile" ? 0 : 1);
  results.sort((a, b) => order(a) - order(b));
  await writeFile(join(OUT, "shifts.json"), JSON.stringify(results, null, 2));
  await writeFile(join(OUT, "report.md"), report(results));
  await rm(join(OUT, ".video"), { recursive: true, force: true });
  console.log(`report: ${join(OUT, "report.md")}`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
