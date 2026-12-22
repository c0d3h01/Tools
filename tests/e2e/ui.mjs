// Interface checks: every control can be reached and clicked on phone,
// tablet and desktop, and nothing traps touch scrolling or covers controls.
//
//   npm run build && node tests/e2e/ui.mjs
//   BASE_URL=https://staging.example node tests/e2e/ui.mjs
import { spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";
import { checkEditors } from "./editors.mjs";

const root = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const REDUCED = process.env.REDUCED_MOTION === "1";
const DEVICES = {
  phone: { ...devices["iPhone 13"] },
  tablet: { viewport: { width: 820, height: 1180 }, hasTouch: true },
  desktop: { viewport: { width: 1440, height: 900 } },
};
const PAGES = ["/", "/tools/", "/tools/merge/", "/tools/crop/", "/tools/hash-file/", "/about/", "/developers/", "/privacy/", "/terms/", "/security/", "/licenses/", "/sponsor/"];
// Served with a 404 status on purpose: the not-found page.
const MISSING = "/no-such-page/";

async function serve() {
  if (process.env.BASE_URL) return { base: process.env.BASE_URL.replace(/\/$/, ""), stop: () => {} };
  const port = 4331;
  const base = `http://localhost:${port}`;
  const child = spawn("npx", ["astro", "preview", "--port", String(port)], { cwd: root, stdio: "ignore", detached: true });
  const stop = () => {
    try {
      process.kill(-child.pid);
    } catch {}
  };
  for (let i = 0; i < 60; i++) {
    try {
      if ((await fetch(base)).ok) return { base, stop };
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
  }
  stop();
  throw new Error("astro preview did not start");
}

/** Interactive elements whose centre is covered by something else once scrolled into view. */
function blockedControls() {
  return (async () => {
    const sel = "a[href], button:not([disabled]), input:not([type=hidden]):not([type=file]):not([disabled]), select, textarea, summary";
    const blocked = [];
    for (const e of document.querySelectorAll(sel)) {
      const cs = getComputedStyle(e);
      const r0 = e.getBoundingClientRect();
      if (!r0.width || !r0.height || cs.visibility === "hidden" || cs.opacity === "0" || e.closest("dialog:not([open]), [hidden], .skip-link, .visually-hidden")) continue;
      e.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
      // A link that wraps has a bounding box whose centre can fall between its
      // lines; aim at the middle of its first line box instead.
      const r = e.getClientRects()[0] ?? e.getBoundingClientRect();
      const x = r.left + r.width / 2;
      const y = r.top + r.height / 2;
      if (x < 0 || y < 0 || x > innerWidth || y > innerHeight) continue; // inside a horizontal scroller
      const hit = document.elementFromPoint(x, y);
      const ok = hit && (hit === e || e.contains(hit) || hit.closest("label")?.contains(e) || e.closest("label")?.contains(hit));
      if (!ok || cs.pointerEvents === "none") blocked.push(`${e.tagName.toLowerCase()} "${(e.getAttribute("aria-label") || e.textContent || "").trim().slice(0, 40)}" covered by ${hit ? `${hit.tagName.toLowerCase()}.${String(hit.className).split(" ")[0]}` : "nothing"}`);
    }
    return blocked;
  })();
}

/** Visible links and buttons inside `root` whose centre is covered (no scrolling). */
function coveredIn(rootSelector) {
  const root = document.querySelector(rootSelector);
  if (!root) return ["root missing"];
  const out = [];
  for (const e of root.querySelectorAll("a[href], button, summary")) {
    const cs = getComputedStyle(e);
    const r = e.getBoundingClientRect();
    if (!r.width || !r.height || cs.visibility === "hidden") continue;
    if (e.tagName !== "SUMMARY" && e.closest("details:not([open])")) continue;
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    if (y > innerHeight || y < 0) continue; // below the fold of a scrolling panel
    const hit = document.elementFromPoint(x, y);
    if (!(hit && (hit === e || e.contains(hit)))) out.push(`"${e.textContent.trim().slice(0, 30)}" under ${hit ? `${hit.tagName.toLowerCase()}.${String(hit.className).split(" ")[0]}` : "nothing"}`);
  }
  return out;
}

/** The content edges of the header, each page container and the footer. They share one shell. */
function shellEdges() {
  const edges = (e) => {
    const r = e.getBoundingClientRect();
    const cs = getComputedStyle(e);
    return `${Math.round(r.left + parseFloat(cs.paddingLeft))}-${Math.round(r.right - parseFloat(cs.paddingRight))}`;
  };
  return [...document.querySelectorAll(".header__inner, main .page, .site-footer__inner")].map(edges);
}

/** Visible elements that reach past the right edge of the page, outside any scroller of their own. */
function overflowing() {
  const width = document.documentElement.clientWidth;
  const out = [];
  for (const e of document.querySelectorAll("header *, main *, footer *")) {
    const r = e.getBoundingClientRect();
    if (!r.width || r.right <= width + 1 || e.closest("[hidden], dialog:not([open]), .visually-hidden, .skip-link")) continue;
    let scroller = false;
    for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) {
      if (/(auto|scroll|hidden|clip)/.test(getComputedStyle(p).overflowX)) {
        scroller = true;
        break;
      }
    }
    if (!scroller) out.push(`${e.tagName.toLowerCase()}.${String(e.className).split(" ")[0]} ends at ${Math.round(r.right)}px of ${width}`);
  }
  return out;
}

/** On a desktop tool page the run button sits in view, in the rail beside the drop area, before and after files arrive. */
async function checkWorkbench(page, base, check) {
  await page.goto(base + "/tools/merge/", { waitUntil: "networkidle" });
  const where = () =>
    page.evaluate(() => {
      const run = document.querySelector(".runner > form button[type=submit]").getBoundingClientRect();
      const main = document.querySelector(".runner__main").getBoundingClientRect();
      return {
        inView: run.top >= 0 && run.bottom <= innerHeight && run.left >= 0 && run.right <= document.documentElement.clientWidth,
        beside: run.left >= main.right && run.top < main.bottom && run.bottom > main.top,
        enabled: !document.querySelector(".runner > form button[type=submit]").disabled,
      };
    });
  const empty = await where();
  check("desktop the run button is in view beside the drop area", empty.inView && empty.beside, JSON.stringify(empty));
  const pdf = join(root, "testdata", "sample.pdf");
  await page.locator(".dropzone input[type=file]").first().setInputFiles([pdf, pdf]);
  await page.waitForSelector(".file-row:nth-child(2)");
  const ready = await where();
  check("desktop with files chosen the run button is ready and in view", ready.inView && ready.beside && ready.enabled, JSON.stringify(ready));
}

/** The way from the home page to a tool's code: every tool is offered, every link on the way lands, and the code copies. */
async function checkIntegration(page, base, check) {
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto(base + "/", { waitUntil: "networkidle" });
  const tools = await page.locator(".tool-row").count();
  const anchors = await page.$$eval('main a[href^="/developers/#"]', (links) => links.map((a) => a.hash));
  await page.goto(base + "/developers/", { waitUntil: "networkidle" });
  const dead = await page.evaluate(
    (more) => [...document.querySelectorAll('main a[href^="#"]')].map((a) => a.hash).concat(more).filter((h) => !document.getElementById(h.slice(1))),
    anchors,
  );
  check("the integration guide's links land on a section", anchors.length > 0 && dead.length === 0, dead.join(" "));
  const offered = await page.locator(".features .tool-row").count();
  check("the integration guide offers every tool", tools > 0 && offered === tools, `${offered} of ${tools}`);
  await page.locator('.features a[href="/tools/compress/#integrate"]').click();
  await page.waitForURL("**/tools/compress/#integrate");
  await page.locator(".sample__copy").first().click();
  await page.waitForFunction(() => document.querySelector(".sample__copy").textContent === "Copied");
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  check("a tool's page copies the code that runs it", copied.includes('runTool("compress"'), copied.split("\n").at(-1));
}

/** The header fits on one line, and the tool list narrows by typing and by file. */
async function checkList(page, base, device, check) {
  await page.goto(base + "/", { waitUntil: "networkidle" });
  const fits = await page.evaluate(() => {
    const h = document.querySelector(".header__inner");
    return h.scrollWidth <= h.clientWidth + 1 && [...h.querySelectorAll("a, button")].every((e) => e.getBoundingClientRect().right <= innerWidth);
  });
  check(`${device} header fits on one line`, fits);
  const sponsor = await page.locator('a[href^="https://github.com/sponsors/"]:visible').count();
  check(`${device} a visible link goes to GitHub Sponsors`, sponsor > 0);
  const covered = await page.evaluate(coveredIn, ".header");
  check(`${device} every header link is clickable`, covered.length === 0, covered.slice(0, 3).join("; "));
  if (device === "desktop") {
    const bottom = await page.evaluate(() => Math.max(...[...document.querySelectorAll(".tool-row")].map((r) => r.getBoundingClientRect().bottom)));
    check(`${device} every tool is on the first screen`, bottom <= 900, `${Math.round(bottom)}px`);
  }

  const shown = () => page.$$eval(".tool-row", (rows) => rows.filter((r) => !r.closest("li").hidden).map((r) => r.dataset.tool));
  // "/" goes to the list's own field; type, move with the arrows, open with Enter.
  await page.keyboard.press("/");
  await page.keyboard.type("word");
  const words = await shown();
  check(`${device} the tool list filters as you type`, words.includes("pdf-to-word") && words.includes("word-to-pdf") && !words.includes("merge") && !words.includes("protect"), words.join(","));
  await page.keyboard.press("ArrowDown");
  const target = await page.$eval(".tool-row[data-active]", (r) => r.getAttribute("href"));
  await Promise.all([page.waitForURL((u) => u.pathname === target), page.keyboard.press("Enter")]);
  check(`${device} arrows and Enter open a tool from the list`, new URL(page.url()).pathname === target, target);

  // A chosen file leaves the tools that open it, and goes along to the next page.
  await page.goto(base + "/", { waitUntil: "networkidle" });
  const pdf = join(root, "testdata", "sample.pdf");
  await page.locator("[data-pick-input]").setInputFiles([pdf, pdf]);
  const several = await shown();
  check(`${device} two PDFs leave the tools that take several PDFs`, several.includes("merge") && several.includes("zip-files") && !several.includes("split") && !several.includes("resize-image"), several.join(","));
  await page.locator("[data-pick]").click();
  const all = await shown();
  check(`${device} clearing the file brings every tool back`, all.length > 40, String(all.length));
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.items.add(new File([new Uint8Array([1, 2, 3])], "photo.PNG", { type: "image/png" }));
    document.querySelector("footer").dispatchEvent(new DragEvent("drop", { dataTransfer: data, bubbles: true, cancelable: true }));
  });
  const image = await shown();
  check(`${device} a picture dropped anywhere leaves the picture tools`, image.includes("resize-image") && image.includes("jpg-to-pdf") && !image.includes("merge"), image.join(","));
  await Promise.all([page.waitForURL((u) => u.pathname === "/tools/resize-image/"), page.locator('.tool-row[data-tool="resize-image"]').click()]);
  const carried = await page.waitForSelector(".file-row", { timeout: 5000 }).then((e) => e.textContent(), () => "");
  check(`${device} the file travels to the tool`, carried.includes("photo.PNG"), carried.trim());
}

/** Search from a page without the list: opens on "/", finds, moves, opens and closes. */
async function checkSearch(page, base, device, check) {
  await page.goto(`${base}/about/`, { waitUntil: "networkidle" });
  await page.keyboard.press("/");
  await page.waitForSelector("dialog.search[open] .search__item", { timeout: 5000 });
  await page.keyboard.type("word");
  const names = await page.$$eval(".search__name", (els) => els.map((e) => e.textContent));
  check(`${device} search finds tools by name`, names.includes("PDF to Word") && names.includes("Word to PDF") && !names.includes("Protect PDF"), names.slice(0, 6).join(", "));
  await page.keyboard.press("ArrowDown");
  const target = await page.$eval('.search__item[aria-selected="true"]', (e) => e.getAttribute("href"));
  await Promise.all([page.waitForURL((u) => u.pathname === target, { timeout: 5000 }), page.keyboard.press("Enter")]);
  check(`${device} Enter opens the selected result`, new URL(page.url()).pathname === target, target);

  await page.goto(`${base}/about/`, { waitUntil: "networkidle" });
  const button = page.locator("[data-search]").first();
  await button.click();
  await page.waitForSelector("dialog.search[open]");
  await page.keyboard.press("Escape");
  const closed = await page.evaluate(() => ({ closed: !document.querySelector("dialog.search").open, focus: document.activeElement?.hasAttribute("data-search") }));
  const usable = (await page.evaluate(blockedControls)).length === 0;
  check(`${device} search closes, returns focus and leaves the page usable`, closed.closed && closed.focus && usable, JSON.stringify(closed));
}

/** The theme switch changes the page and is remembered. */
async function checkTheme(page, base, device, check) {
  await page.goto(`${base}/`, { waitUntil: "networkidle" });
  const theme = () => page.evaluate(() => [document.documentElement.dataset.theme, document.querySelector("[data-theme-toggle]").getAttribute("aria-pressed")].join(" "));
  const before = await theme();
  await page.locator("[data-theme-toggle]").click();
  const after = await theme();
  await page.reload({ waitUntil: "networkidle" });
  const kept = await theme();
  check(`${device} the theme switches and is remembered`, before === "light false" && after === "dark true" && kept === after, [before, after, kept].join(" → "));
}

async function main() {
  const { base, stop } = await serve();
  const browser = await chromium.launch();
  const failures = [];
  const check = (name, ok, detail = "") => {
    console.log(`${ok ? "✓" : "✗"} ${name}${detail ? `  ${detail}` : ""}`);
    if (!ok) failures.push(name);
  };
  try {
    // Each size has its own browser context, so they can run side by side.
    const devices = Object.entries(DEVICES).map(async ([device, options]) => {
      const context = await browser.newContext({ ...options, reducedMotion: REDUCED ? "reduce" : "no-preference" });
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));

      for (const path of [...PAGES, MISSING]) {
        const res = await page.goto(base + path, { waitUntil: "networkidle" });
        if (!(res?.ok() || (path === MISSING && res?.status() === 404))) {
          check(`${device} ${path} loads`, false, `HTTP ${res?.status()}`);
          continue;
        }
        const blocked = await page.evaluate(blockedControls);
        check(`${device} ${path} every control is clickable`, blocked.length === 0, blocked.slice(0, 3).join("; "));
        const over = await page.evaluate(overflowing);
        check(`${device} ${path} nothing runs off the right edge`, over.length === 0, over.slice(0, 3).join("; "));
        const edges = await page.evaluate(shellEdges);
        check(`${device} ${path} header, page and footer share one width`, edges.length >= 3 && new Set(edges).size === 1, edges.join(" "));
      }

      if (device === "desktop") await checkWorkbench(page, base, check);
      if (device === "desktop") await checkIntegration(page, base, check);
      await checkList(page, base, device, check);
      await checkSearch(page, base, device, check);
      await checkTheme(page, base, device, check);
      await checkEditors(page, base, device, check);

      check(`${device} no page errors`, errors.length === 0, errors[0]?.slice(0, 160));
      await context.close();
    });
    await Promise.all(devices);
  } finally {
    await browser.close();
    stop();
  }
  if (REDUCED) console.log("(run with reduced motion)");
  console.log(failures.length ? `\n${failures.length} UI check(s) failed` : "\nAll UI checks passed");
  process.exit(failures.length ? 1 : 0);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
