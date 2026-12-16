// Builds the three WebAssembly modules into target/modules/:
// tools-core.wasm, which every tool loads; tools-core-pdf.wasm, which draws
// PDF pages; and tools-core-ocr.wasm, which recognises text. The last two
// are loaded only by the tools that need them.
import { execFileSync } from "node:child_process";
import { copyFile, mkdir } from "node:fs/promises";

const built = "target/wasm32-unknown-unknown/release/tools_wasm.wasm";
// The OCR module uses WebAssembly SIMD, which reads a full page about three
// times faster. Browsers have had it since 2021 (Safari since 16.4, 2023);
// the other modules leave it out so every tool still runs on older ones.
const modules = [
  ["tools-core.wasm", "basic", ""],
  ["tools-core-pdf.wasm", "pdf", ""],
  ["tools-core-ocr.wasm", "ocr", "-C target-feature=+simd128"],
];
await mkdir("target/modules", { recursive: true });
for (const [file, features, rustflags] of modules) {
  execFileSync(
    "cargo",
    ["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "tools-wasm", "--no-default-features", "--features", features],
    { stdio: "inherit", env: { ...process.env, RUSTFLAGS: rustflags } },
  );
  await copyFile(built, `target/modules/${file}`);
}
