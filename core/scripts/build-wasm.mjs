// Builds the three WebAssembly modules into core/modules/, with a manifest:
// tools-core.wasm, which every tool loads; tools-core-pdf.wasm, which draws
// PDF pages; and tools-core-ocr.wasm, which recognises text. The last two
// are loaded only by the tools that need them.
//
// The modules are committed, so the site builds and deploys without Rust.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { sourceHash } from "./source-hash.mjs";

const core = new URL("../", import.meta.url);
const built = new URL("target/wasm32-unknown-unknown/release/tools_wasm.wasm", core);
const out = new URL("modules/", core);

// The OCR module uses WebAssembly SIMD, which reads a full page about three
// times faster. Browsers have had it since 2021 (Safari since 16.4, 2023);
// the other modules leave it out so every tool still runs on older ones.
const modules = [
  ["wasm", "tools-core.wasm", "basic", ""],
  ["pdf", "tools-core-pdf.wasm", "pdf", ""],
  ["ocr", "tools-core-ocr.wasm", "ocr", "-C target-feature=+simd128"],
];

const workspace = await readFile(new URL("Cargo.toml", core), "utf8");
const manifest = { version: /^version\s*=\s*"([^"]+)"/m.exec(workspace)[1], source: await sourceHash() };

await mkdir(out, { recursive: true });
for (const [key, file, features, rustflags] of modules) {
  execFileSync(
    "cargo",
    ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "-p", "tools-wasm", "--no-default-features", "--features", features],
    {
      cwd: fileURLToPath(core),
      stdio: "inherit",
      env: { ...process.env, RUSTFLAGS: rustflags, CARGO_TARGET_DIR: fileURLToPath(new URL("target/", core)) },
    },
  );
  await copyFile(built, new URL(file, out));
  const bytes = await readFile(built);
  manifest[key] = { file, bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
}
await writeFile(new URL("manifest.json", out), JSON.stringify(manifest, null, 2) + "\n");
console.log(manifest);
