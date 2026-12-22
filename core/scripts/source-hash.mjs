// A fingerprint of everything that decides what the WebAssembly modules
// contain. The build writes it to modules/manifest.json, and the site's unit
// tests compare it with the source, so a core change without a rebuild fails
// on any machine, with or without Rust.
import { createHash } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";

const core = new URL("../", import.meta.url);

/** SHA-256 over the names and contents of the build's inputs. */
export async function sourceHash() {
  const files = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "scripts/build-wasm.mjs"];
  for (const crate of await readdir(new URL("crates/", core), { withFileTypes: true })) {
    if (!crate.isDirectory()) continue;
    const dir = `crates/${crate.name}`;
    files.push(`${dir}/Cargo.toml`);
    for (const entry of await readdir(new URL(`${dir}/src/`, core), { recursive: true })) {
      if (entry.endsWith(".rs")) files.push(`${dir}/src/${entry.replaceAll("\\", "/")}`);
    }
  }
  const hash = createHash("sha256");
  for (const file of files.sort()) {
    // Git may check text out with CRLF on Windows; the source is the same.
    const text = (await readFile(new URL(file, core), "utf8")).replaceAll("\r\n", "\n");
    hash.update(`${file}\0${text}\0`);
  }
  return hash.digest("hex");
}
