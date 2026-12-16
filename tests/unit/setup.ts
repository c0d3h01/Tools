import { readFileSync } from "node:fs";
import { loadCore, setCoreSource } from "~/engine/core";

// Tools' Rust core, read from the committed build instead of fetched.
setCoreSource(() => readFileSync(new URL("../../vendor/tools-core/tools-core.wasm", import.meta.url)));
await loadCore();
