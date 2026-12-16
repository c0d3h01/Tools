// Puts the built module and its JavaScript side in dist/, with a manifest
// the site checks when it updates its pinned copy.
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, rm, writeFile } from "node:fs/promises";

const wasm = "target/wasm32-unknown-unknown/release/tools_wasm.wasm";
await rm("dist", { recursive: true, force: true });
await mkdir("dist");
await copyFile(wasm, "dist/tools-core.wasm");
await copyFile("js/tools-core.js", "dist/tools-core.js");
await copyFile("js/tools-core.d.ts", "dist/tools-core.d.ts");
await copyFile("LICENSE", "dist/LICENSE");
const bytes = await readFile("dist/tools-core.wasm");
const cargo = await readFile("crates/wasm/Cargo.toml", "utf8");
const workspace = await readFile("Cargo.toml", "utf8");
const version = /^version\s*=\s*"([^"]+)"/m.exec(workspace)?.[1] ?? /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1];
const manifest = {
  version,
  commit: process.env.GITHUB_SHA ?? null,
  wasm: { file: "tools-core.wasm", bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") },
};
await writeFile("dist/manifest.json", JSON.stringify(manifest, null, 2) + "\n");
console.log(manifest);
