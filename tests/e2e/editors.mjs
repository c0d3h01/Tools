// The interactive editors, used the way people do: with a pointer and with
// the keyboard. ui.mjs runs these on phone, tablet and desktop.
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const data = (name) => join(dirname(dirname(dirname(fileURLToPath(import.meta.url)))), "testdata", name);

async function open(page, base, tool, files, ready) {
  await page.goto(`${base}/tools/${tool}/`, { waitUntil: "networkidle" });
  await page.locator(".dropzone input[type=file]").first().setInputFiles(files);
  await page.waitForSelector(ready, { timeout: 20_000 });
}

/** Drags between two points given as fractions of the stage. */
async function drag(page, from, to) {
  await page.locator(".stage").scrollIntoViewIfNeeded();
  const r = await page.locator(".stage").boundingBox();
  const at = ([x, y]) => [r.x + x * r.width, r.y + y * r.height];
  await page.mouse.move(...at(from));
  await page.mouse.down();
  await page.mouse.move(...at([(from[0] + to[0]) / 2, (from[1] + to[1]) / 2]));
  await page.mouse.move(...at(to));
  await page.mouse.up();
}

/** The first area as fractions of the stage: left, top, right, bottom. */
const frame = (page, i = 0) =>
  page.evaluate((i) => {
    const s = document.querySelector(".stage").getBoundingClientRect();
    const a = document.querySelectorAll(".area")[i].getBoundingClientRect();
    return [(a.left - s.left) / s.width, (a.top - s.top) / s.height, (a.right - s.left) / s.width, (a.bottom - s.top) / s.height];
  }, i);
const near = (a, b, slack = 0.015) => a.every((n, i) => Math.abs(n - b[i]) <= slack);
const show = (f) => f.map((n) => n.toFixed(2)).join(" ");

async function run(page) {
  await page.locator(".runner > form button[type=submit]").click();
  await page.waitForSelector("#results-title, .notice--danger", { timeout: 60_000 });
  return page.locator("#results-title").count();
}

async function saved(page) {
  const [d] = await Promise.all([page.waitForEvent("download"), page.locator(".download .btn--primary").first().click()]);
  return readFile(await d.path());
}

export async function checkEditors(page, base, device, check) {
  // Crop image: size a corner, move the frame, use the keyboard, lock a shape, save.
  await open(page, base, "crop-image", [data("sample-image.png")], ".area");
  const start = await frame(page);
  check(`${device} the crop frame starts inside the image`, near(start, [0.1, 0.1, 0.9, 0.9]), show(start));
  await drag(page, [0.9, 0.9], [0.6, 0.7]);
  const sized = await frame(page);
  check(`${device} dragging a corner sizes the frame`, near(sized, [0.1, 0.1, 0.6, 0.7]), show(sized));
  await drag(page, [0.35, 0.4], [0.55, 0.5]);
  const moved = await frame(page);
  check(`${device} dragging inside moves the frame`, near(moved, [0.3, 0.2, 0.8, 0.8]), show(moved));
  await drag(page, [0.55, 0.5], [3, 3]);
  const edge = await frame(page);
  check(`${device} the frame stops at the image's edge`, near(edge, [0.5, 0.4, 1, 1]), show(edge));
  await page.locator(".area").focus();
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowLeft");
  const nudged = await frame(page);
  await page.keyboard.press("Shift+ArrowUp");
  const shorter = await frame(page);
  check(`${device} arrow keys move and size the frame`, nudged[0] < edge[0] && shorter[3] < nudged[3] && Math.abs(shorter[1] - nudged[1]) < 0.002, `${show(nudged)} | ${show(shorter)}`);
  await page.locator("#crop-image-shape").selectOption("1:1");
  await page.waitForFunction(() => {
    const r = document.querySelector(".area").getBoundingClientRect();
    return Math.abs(r.width - r.height) < 1.5;
  });
  const label = await page.locator(".area").getAttribute("aria-label");
  const [, w, h] = /(\d+) × (\d+)/.exec(label);
  const ok = await run(page);
  const png = ok ? await saved(page) : Buffer.alloc(24);
  const [pw, ph] = [png.readUInt32BE(16), png.readUInt32BE(20)];
  check(`${device} the saved crop is the size the editor showed`, pw === Number(w) && ph === Number(h) && Math.abs(pw - ph) <= 1, `${w}×${h} shown, ${pw}×${ph} saved`);

  // Crop PDF: the frame and the margin fields follow each other.
  await open(page, base, "crop", [data("sample.pdf")], ".area");
  await page.locator("#crop-left").fill("20");
  const typed = await frame(page);
  check(`${device} typed margins move the page frame`, Math.abs(typed[0] - 0.2) < 0.005, show(typed));
  await drag(page, [0.95, 0.95], [0.7, 0.6]);
  const margins = await Promise.all(["right", "bottom"].map((k) => page.locator(`#crop-${k}`).inputValue()));
  check(`${device} dragging the page frame fills in the margins`, Math.abs(margins[0] - 30) < 1.5 && Math.abs(margins[1] - 40) < 1.5, margins.join(", "));
  check(`${device} a dragged PDF crop saves`, (await run(page)) === 1);

  // Redact: draw on two pages, delete one, save.
  await open(page, base, "redact", [data("sample.pdf")], ".stage");
  await drag(page, [0.1, 0.05], [0.8, 0.2]);
  await drag(page, [0.8, 0.6], [0.2, 0.5]);
  const drawn = await frame(page, 1);
  check(`${device} areas are drawn in any direction`, near(drawn, [0.2, 0.5, 0.8, 0.6]), show(drawn));
  await page.keyboard.press("Delete");
  await page.getByRole("button", { name: "Next page" }).click();
  await page.waitForFunction(() => document.querySelector(".stage") && !document.querySelector(".area"));
  await drag(page, [0.2, 0.2], [0.5, 0.4]);
  const summary = await page.locator("#redact-help").textContent();
  check(`${device} drawn areas are counted and Delete removes one`, summary.includes("2 areas on 2 pages"), summary.trim().slice(0, 40));
  const redacted = await run(page);
  const report = redacted ? await page.locator(".runner").innerText() : "";
  check(`${device} drawn areas are redacted`, /Areas drawn\s*2/.test(report) && /images\s*1, 2/.test(report), report.replace(/\s+/g, " ").slice(0, 160));

  // Pages: clicking writes the list, typing marks the pages, and order counts for Extract.
  const pressed = () => page.$$eval(".thumb", (els) => els.flatMap((e, i) => (e.getAttribute("aria-pressed") === "true" ? [i + 1] : [])).join());
  await open(page, base, "extract-pages", [data("sample.pdf")], ".thumb");
  await page.waitForFunction(() => document.querySelector(".thumb canvas").width > 0);
  await page.locator(".thumb").nth(2).click();
  await page.locator(".thumb").nth(0).click();
  const list = await page.locator("#extract-pages-pages").inputValue();
  check(`${device} clicked pages are listed in the order chosen`, list === "3, 1", list);
  await page.locator("#extract-pages-pages").fill("2-4");
  check(`${device} typed pages are marked`, (await pressed()) === "2,3,4", await pressed());
  check(`${device} chosen pages are extracted`, (await run(page)) === 1);
  await open(page, base, "remove-pages", [data("sample.pdf")], ".thumb");
  await page.locator(".thumb").nth(0).click();
  await page.locator(".thumb").nth(2).click({ modifiers: ["Shift"] });
  const run3 = await page.locator("#remove-pages-pages").inputValue();
  check(`${device} Shift-click chooses a run of pages`, run3 === "1-3", run3);

  // Rotate image: the preview turns with the options.
  await open(page, base, "rotate-image", [data("sample-image.png")], ".turn canvas");
  const wide = await page.locator(".turn canvas").evaluate((e) => [e.clientWidth, Math.round(e.getBoundingClientRect().width)]);
  await page.locator(".segmented__option", { hasText: "None" }).click();
  const flat = await page.locator(".turn canvas").evaluate((e) => [e.clientWidth, Math.round(e.getBoundingClientRect().width)]);
  check(`${device} the picture turns with the options`, wide[0] !== wide[1] && flat[0] === flat[1], JSON.stringify([wide, flat]));
}
