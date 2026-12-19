// Interface checks: every control can be reached and clicked on phone,
// tablet and desktop, and nothing traps touch scrolling or covers controls.
//
//   npm run build && node tests/e2e/ui.mjs
//   BASE_URL=https://staging.example node tests/e2e/ui.mjs
import { spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";

const root = dirname(dirname(dirname(fileURLToPath(import.meta.url))));
const REDUCED = process.env.REDUCED_MOTION === "1";
const DEVICES = {
  phone: { ...devices["iPhone 13"] },
  tablet: { viewport: { width: 820, height: 1180 }, hasTouch: true },
  desktop: { viewport: { width: 1440, height: 900 } },
};
const PAGES = ["/", "/tools/", "/tools/merge/", "/tools/crop/", "/tools/hash-file/", "/about/", "/privacy/", "/terms/", "/security/", "/licenses/", "/sponsor/"];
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

/** The header fits on one line, and the tool list filters and works from the keyboard. */
async function checkHeader(page, base, device, check) {
  await page.goto(base + "/", { waitUntil: "networkidle" });
  const fits = await page.evaluate(() => {
    const h = document.querySelector(".header__inner");
    return h.scrollWidth <= h.clientWidth + 1 && [...h.querySelectorAll("a, button")].every((e) => e.getBoundingClientRect().right <= innerWidth);
  });
  check(`${device} header fits on one line`, fits);
  const covered = await page.evaluate(coveredIn, ".header");
  check(`${device} every header link is clickable`, covered.length === 0, covered.slice(0, 3).join("; "));

  // Filter, move with the arrows, open with Enter.
  await page.goto(base + "/tools/", { waitUntil: "networkidle" });
  const filter = page.locator("[data-tool-filter]");
  await filter.click();
  await filter.fill("word");
  const shown = await page.$$eval(".tool-row", (rows) => rows.filter((r) => !r.closest("li").hidden).map((r) => r.dataset.tool));
  check(`${device} the tool list filters as you type`, shown.includes("pdf-to-word") && shown.includes("word-to-pdf") && !shown.includes("merge"), shown.join(","));
  await page.keyboard.press("ArrowDown");
  const target = await page.$eval(".tool-row[data-active]", (r) => r.getAttribute("href"));
  await page.locator("[data-tool-filter]").focus();
  await Promise.all([page.waitForURL((u) => u.pathname === target), page.keyboard.press("Enter")]);
  check(`${device} arrows and Enter open a tool from the list`, new URL(page.url()).pathname === target, target);

  // Hovering a row marks it active (its name is underlined), in any column.
  if (device === "desktop") {
    await page.goto(base + "/tools/", { waitUntil: "networkidle" });
    await page.hover('.tool-row[data-tool="compress"]');
    const hovered = await page.evaluate(() => document.querySelector('.tool-row[data-tool="compress"]').hasAttribute("data-active"));
    check(`${device} hovering a row marks it active`, hovered);
  }
}

// Motion runs on springs, which settle in their own time; wait for the
// drawer's own transitions to finish instead of guessing a duration.
const settled = (page) =>
  page.waitForFunction(() => ![".drawer__panel", ".drawer__scrim"].some((s) => document.querySelector(s)?.getAnimations().some((a) => a.playState === "running")), null, { timeout: 3000 });

/** The tools drawer: opens from the header, switches groups, links work, Escape closes it. */
async function checkDrawer(page, base, device, check) {
  await page.goto(base + "/tools/merge/", { waitUntil: "networkidle" });
  const trigger = page.locator("[data-drawer-trigger]");
  await trigger.click();
  await page.waitForSelector('[data-drawer][data-state="open"]', { state: "attached" });
  await settled(page);
  const open = await page.evaluate(() => {
    const panel = document.querySelector(".drawer__panel").getBoundingClientRect();
    return {
      expanded: document.querySelector("[data-drawer-trigger]").getAttribute("aria-expanded"),
      inView: panel.width > 200 && panel.height > 200 && panel.right <= innerWidth + 1 && panel.left >= -1,
    };
  });
  check(`${device} the tools drawer opens on screen`, open.expanded === "true" && open.inView, JSON.stringify(open));
  const covered = await page.evaluate(async () => {
    const out = [];
    for (const e of document.querySelectorAll(".drawer__panel a[href], .drawer__panel button")) {
      if (!e.getClientRects().length || getComputedStyle(e).visibility === "hidden") continue;
      e.scrollIntoView({ block: "nearest", behavior: "instant" });
      await new Promise((r) => requestAnimationFrame(r));
      const r = e.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      if (!(hit && (hit === e || e.contains(hit)))) out.push(`"${e.textContent.trim().slice(0, 30)}" under ${hit ? `${hit.tagName.toLowerCase()}.${String(hit.className).split(" ")[0]}` : "nothing"}`);
    }
    return out;
  });
  check(`${device} every drawer link is clickable`, covered.length === 0, covered.slice(0, 3).join("; "));

  if (device === "desktop") {
    const selected = await page.$eval('[data-drawer-tab][aria-selected="true"]', (t) => t.dataset.drawerTab);
    check(`${device} the drawer opens on the current tool's group`, selected === "organize", selected);
    await page.keyboard.press("ArrowDown");
    const next = await page.$eval('[data-drawer-tab][aria-selected="true"]', (t) => t.dataset.drawerTab);
    const shown = await page.$eval("[data-drawer-panel][data-active]", (p) => p.dataset.drawerPanel);
    check(`${device} arrow keys switch drawer groups`, next !== "organize" && shown === next, `${next} / ${shown}`);
  }

  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.querySelector("[data-drawer]").hidden, null, { timeout: 3000 }).catch(() => {});
  const closed = await page.evaluate(() => ({
    hidden: document.querySelector("[data-drawer]").hidden,
    focus: document.activeElement?.hasAttribute("data-drawer-trigger"),
  }));
  check(`${device} Escape closes the drawer and returns focus`, closed.hidden && closed.focus, JSON.stringify(closed));

  await trigger.click();
  await page.waitForSelector('[data-drawer][data-state="open"]', { state: "attached" });
  await page.waitForTimeout(450);
  const link = page.locator('.drawer__tool[href="/tools/compress/"]');
  if (device !== "desktop") await link.scrollIntoViewIfNeeded();
  else await page.hover('[data-drawer-tab="optimize"]');
  await Promise.all([page.waitForURL((u) => u.pathname === "/tools/compress/"), link.click()]);
  check(`${device} a drawer link opens its tool`, new URL(page.url()).pathname === "/tools/compress/");
}

/** The search panel: grouped results, category filter, keyboard, and a clean close. */
async function checkSearch(page, base, device, check) {
  await page.goto(`${base}/`, { waitUntil: "networkidle" });
  await page.keyboard.press("/");
  await page.waitForSelector("dialog.palette[open] .palette__item", { timeout: 5000 });
  await page.keyboard.type("word");
  await page.waitForTimeout(150);
  const words = await page.$$eval(".palette__item .palette__name", (els) => els.map((e) => e.textContent.trim()));
  check(`${device} search finds tools by name`, words.includes("PDF to Word") && words.includes("Word to PDF") && !words.includes("Protect PDF"), words.slice(0, 6).join(", "));
  await page.locator('.palette__filter[data-group="security"]').click();
  await page.locator(".palette__input").fill("");
  await page.waitForTimeout(150);
  const groups = await page.$$eval(".palette__item", (els) => [...new Set(els.map((e) => e.dataset.group))]);
  check(`${device} search filters by category`, groups.length === 1 && groups[0] === "security", groups.join(","));
  if (await page.locator(".palette__preview").isVisible()) {
    const same = await page.evaluate(() => document.querySelector(".preview__name")?.textContent === document.querySelector('.palette__item[aria-selected="true"] .palette__name')?.textContent);
    check(`${device} search preview follows the selection`, same);
  }
  await page.keyboard.press("ArrowDown");
  const target = await page.$eval('.palette__item[aria-selected="true"]', (e) => e.getAttribute("href"));
  await Promise.all([page.waitForURL((u) => u.pathname === target, { timeout: 5000 }), page.keyboard.press("Enter")]);
  check(`${device} Enter opens the selected result`, new URL(page.url()).pathname === target, target);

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
    for (const [device, options] of Object.entries(DEVICES)) {
      const context = await browser.newContext({ ...options, reducedMotion: REDUCED ? "reduce" : "no-preference" });
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (e) => errors.push(e.message));


      // A minified CSS time must reach Web Animations as milliseconds.
      if (device === "desktop" && !REDUCED) {
        await page.goto(base + "/", { waitUntil: "networkidle" });
        await page.evaluate(() => {
          document.documentElement.style.setProperty("--spring-smooth-duration", ".515s");
          const animate = Element.prototype.animate;
          Element.prototype.animate = function (keyframes, options) {
            if (options?.pseudoElement === "::view-transition-new(root)") window.__themeDuration = options.duration;
            return animate.call(this, keyframes, options);
          };
        });
        await page.locator("header .theme-toggle").first().click();
        await page.waitForFunction(() => window.__themeDuration != null);
        const duration = await page.evaluate(() => window.__themeDuration);
        check("theme reveal uses milliseconds", duration === 515, "duration=" + duration);
      }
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
      await checkHeader(page, base, device, check);
      await checkDrawer(page, base, device, check);
      await checkSearch(page, base, device, check);

      // The search palette closes cleanly and leaves the page usable.
      await page.goto(`${base}/tools/`, { waitUntil: "networkidle" });
      await page.locator("[data-palette]:visible").first().click();
      await page.waitForSelector("dialog.palette[open]");
      await page.keyboard.press("Escape");
      const paletteClosed = await page.evaluate(() => !document.querySelector("dialog.palette")?.open);
      const stillUsable = (await page.evaluate(blockedControls)).length === 0;
      check(`${device} palette closes and the page stays usable`, paletteClosed && stillUsable);

      check(`${device} no page errors`, errors.length === 0, errors[0]?.slice(0, 160));
      await context.close();
    }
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
