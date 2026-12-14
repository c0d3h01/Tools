import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.BASE_URL ?? "http://localhost:4321";
const browser = await chromium.launch({executablePath:process.env.TOOLS_CHROMIUM});
try {
  const page = await browser.newPage({viewport:{width:360,height:820},reducedMotion:"reduce"});
  const failures = [];
  page.on("pageerror", e=>failures.push(e.message));
  page.on("request", r=>{
    if (r.method() !== "GET" || new URL(r.url()).pathname.startsWith("/api/")) failures.push(r.url());
  });
  for(const lang of ["es","en"]) {
    const index = await (await page.request.get(base+"/"+lang+"/search-index.json")).json();
    assert.equal(index.tools.length,53);
    assert.ok(index.tools.every(t=>t.href.startsWith("/"+lang+"/tools/")));
    for (const path of ["/", "/tools/merge/", "/tools/qr-code/"]) {
      await page.goto(base+"/"+lang+path,{waitUntil:"networkidle"});
      assert.equal(await page.locator("html").getAttribute("lang"),lang);
      assert.equal(await page.locator('link[hreflang]').count(),3);
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),lang+path);
    }
  }
  await page.goto(base+"/es/",{waitUntil:"networkidle"});
  await page.locator("[data-tool-filter]").fill("paginas");
  assert.ok(await page.locator('[data-tool="remove-pages"]').isVisible());
  await page.locator(".dropzone input").setInputFiles(["testdata/sample.pdf","testdata/form.pdf"]);
  await page.getByRole("button",{name:"Unir PDF",exact:true}).click();
  await page.waitForURL("**/es/tools/merge/");
  await page.locator(".actions__run").click();
  await page.getByRole("button",{name:"Descargar",exact:true}).waitFor();
  await page.locator(".language").click();
  await page.waitForURL("**/en/tools/merge/");
  // Isolate the browser API to verify text extraction, translation, output
  // generation and cleanup even when the browser lacks installed models.
  await page.addInitScript(()=>{
    Object.defineProperty(window,"Translator",{value:{create:async()=>({
      translate:async text=>"Traducción "+text,
      destroy(){window.modelReleased=true;}
    })},configurable:true});
  });
  await page.goto(base+"/es/tools/translate/",{waitUntil:"networkidle"});
  await page.locator(".dropzone input").setInputFiles("testdata/sample.pdf");
  await page.locator(".actions__run").click();
  await page.locator(".download").nth(1).waitFor();
  assert.ok(await page.evaluate(()=>window.modelReleased));
  assert.deepEqual(failures,[]);
  console.log("Locale routes, mobile layout, handoff, merge and simulated translation passed");
} finally {
  await browser.close();
}
