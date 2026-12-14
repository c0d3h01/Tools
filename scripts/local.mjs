import { chromium } from "playwright";
import { fileURLToPath } from "node:url";
import { resolve, sep } from "node:path";
import { TOOLS } from "../src/catalog/tools.ts";

const dist = fileURLToPath(new URL("../dist/", import.meta.url));
const origin = "https://tools.local";
export async function run(id, args, signal) {
  if (!TOOLS.some(t=>t.id===id)) throw Error("Unknown tool");
  const browser = await chromium.launch({ executablePath: process.env.TOOLS_CHROMIUM });
  const close = () => browser.close();
  const timeout = setTimeout(close, 300_000);
  signal?.addEventListener("abort", close, {once:true});
  try {
    signal?.throwIfAborted();
    const context = await browser.newContext({serviceWorkers:"block"});
    // Fulfil requests directly from the build. No listening socket or remote page.
    await context.route("**/*", async route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin || route.request().method() !== "GET") return route.abort();
      const path = resolve(dist, "."+decodeURIComponent(url.pathname));
      if (!path.startsWith(dist) || path.endsWith(sep)) return route.abort();
      await route.fulfill({ path }).catch(()=>route.abort());
    });
    const page = await context.newPage();
    await page.goto(origin+"/local/index.html");
    await page.waitForFunction(()=>typeof window.runLocal==="function");
    return await page.evaluate(async ({id,args})=>{
      const decode = ({name,type="",base64}) => ({name,type,bytes:Uint8Array.fromBase64(base64)});
      const files = (args.files ?? []).map(decode);
      const assets = Object.fromEntries(Object.entries(args.assets ?? {}).map(([k,v])=>[k,decode(v)]));
      const result = await window.runLocal(id,files,args.options,assets);
      return {...result,files:result.files.map(({name,type,bytes})=>({name,type,base64:bytes.toBase64()}))};
    }, {id,args});
  } finally {
    clearTimeout(timeout);
    signal?.removeEventListener("abort",close);
    await close();
  }
}
