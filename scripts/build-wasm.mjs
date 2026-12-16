// Builds the two WebAssembly modules into target/modules/:
// tools-core.wasm, which every tool loads, and tools-core-pdf.wasm, which
// draws PDF pages and is loaded only by the tools that need it.
import { execFileSync } from "node:child_process";
import { copyFile, mkdir } from "node:fs/promises";

const built = "target/wasm32-unknown-unknown/release/tools_wasm.wasm";
const modules = [
  ["tools-core.wasm", "basic"],
  ["tools-core-pdf.wasm", "pdf"],
];
await mkdir("target/modules", { recursive: true });
for (const [file, features] of modules) {
  execFileSync(
    "cargo",
    ["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "tools-wasm", "--no-default-features", "--features", features],
    { stdio: "inherit" },
  );
  await copyFile(built, `target/modules/${file}`);
}
