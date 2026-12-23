// Checks the Rust pages in Chromium, against a served copy of ui/dist.
//
//   npx wrangler dev --assets ui/dist --port 8802
//   node ui/test.mjs
import { chromium } from "playwright";
import { readFile } from "node:fs/promises";

const base = process.env.BASE_URL ?? "http://localhost:8802";
const browser = await chromium.launch();
let failures = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failures++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${detail}`}`);
};

async function open(path, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, permissions: ["clipboard-read", "clipboard-write"], ...options });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  page.problems = [];
  page.on("pageerror", (e) => page.problems.push(e.message));
  page.on("console", (m) => ["error", "warning"].includes(m.type()) && page.problems.push(m.text()));
  await page.goto(base + path, { waitUntil: "networkidle" });
  return page;
}

const jobs = {
  async "home and search"() {
    const page = await open("/");
    const wasm = await page.evaluate(() => performance.getEntriesByType("resource").filter((r) => r.name.endsWith(".wasm")).length);
    check("home loads no WebAssembly until it is needed", wasm === 0, wasm);
    await page.keyboard.press("Control+k");
    await page.waitForSelector("dialog[open]");
    for (const [query, name] of [["shrink pdf", "Compress PDF"], ["join pdfs", "Merge PDF"], ["image to text", "OCR PDF"]]) {
      await page.fill("dialog input", query);
      const first = await page.textContent(".hits a b");
      check(`search: ${query}`, first === name, first);
    }
    await page.fill("dialog input", "qwxyz");
    check("search says when nothing matches", (await page.textContent(".none")).includes("No tool matches"));
    await page.fill("dialog input", "json");
    await page.keyboard.press("ArrowDown");
    check("arrow keys move the choice", (await page.getAttribute(".hits a:nth-of-type(2)", "aria-selected")) === "true");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    await page.waitForURL("**/tools/json-to-csv/");
    check("no errors on home", !page.problems.length, page.problems.join(" | "));
  },
  async "format json"() {
    const page = await open("/tools/format-json/");
    await page.fill("#text", '{"b":1,"a":[1,2]}');
    await page.click("text=Format JSON >> nth=-1", { trial: true }).catch(() => {});
    await page.click("button[type=submit]");
    await page.waitForSelector("pre");
    check("pasted text is formatted", (await page.textContent("pre")) === '{\n  "b": 1,\n  "a": [\n    1,\n    2\n  ]\n}\n', await page.textContent("pre"));
    await page.click("text=Smallest");
    await page.waitForFunction(() => document.querySelector("pre")?.textContent === '{"b":1,"a":[1,2]}');
    check("changing an option updates the result and keeps the input", (await page.inputValue("#text")).length > 0);
    await page.check("[name=sort]");
    await page.waitForFunction(() => document.querySelector("pre")?.textContent === '{"a":[1,2],"b":1}');
    await page.click("text=Copy");
    await page.waitForSelector("text=Copied");
    check("copy", (await page.evaluate(() => navigator.clipboard.readText())) === '{"a":[1,2],"b":1}');
    const [saved] = await Promise.all([page.waitForEvent("download"), page.click("text=Download")]);
    check("download", saved.suggestedFilename() === "data-min.json" && (await readFile(await saved.path(), "utf8")) === '{"a":[1,2],"b":1}', saved.suggestedFilename());
    await page.setInputFiles("#file", { name: "bad.json", mimeType: "application/json", buffer: Buffer.from('{"id":1,') });
    await page.click("button[type=submit]");
    const error = await page.textContent(".error");
    check("a mistake in a file says where", error.includes("bad.json") && error.includes("line 1, column 9"), error);
    await page.click("[aria-label='Remove file']");
    check("removing the file brings the text back", await page.isVisible("#text"));
    check("no errors on the tool page", !page.problems.length, page.problems.join(" | "));
  },
  async "before the code loads"() {
    const page = await browser.newPage();
    let release;
    const held = new Promise((r) => (release = r));
    await page.route(/loader\.js$/, async (r) => (await held, r.continue()));
    await page.goto(base + "/tools/format-json/", { waitUntil: "commit" });
    await page.fill("#text", "[1]");
    await page.click("text=Smallest");
    await page.click("button[type=submit]");
    release();
    await page.waitForSelector("pre");
    check("input and a click made early are kept", (await page.textContent("pre")) === "[1]", await page.textContent("pre"));
  },
  async "without JavaScript"() {
    const page = await open("/", { javaScriptEnabled: false, viewport: { width: 375, height: 812 } });
    check("every tool is a link", (await page.locator("main .rows a").count()) === 50);
    await page.click("[aria-label=Menu]");
    check("the phone menu opens", await page.isVisible("#menu"));
  },
  async layout() {
    for (const width of [320, 375, 768, 1440]) {
      for (const path of ["/", "/tools/format-json/"]) {
        const page = await open(path, { viewport: { width, height: 800 } });
        const r = await page.evaluate(() => ({
          over: document.documentElement.scrollWidth - innerWidth,
          small: [...document.querySelectorAll("a, button, summary, label.choice, label.check, label.button")].filter((e) => { const b = e.getBoundingClientRect(); return b.height && b.height < 43.500 && !e.matches(".skip"); }).map((e) => e.textContent.trim()),
        }));
        check(`${width}px ${path}: fits, and targets are 44px`, r.over <= 0 && !r.small.length, JSON.stringify(r));
        await page.context().close();
      }
    }
  },
};
await Promise.all(Object.entries(jobs).map(([name, job]) => job().catch((e) => check(name, false, e.message.split("\n").slice(0, 3).join(" ")))));
await browser.close();
process.exit(failures ? 1 : 0);
