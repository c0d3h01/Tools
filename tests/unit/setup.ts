import { readFileSync } from "node:fs";
import { loadCore, setCoreSource } from "~/engine/core";
import { setDrawLoader } from "~/engine/pdf/draw";

// Tools' Rust core, read from the committed build instead of fetched.
setCoreSource(() => readFileSync(new URL("../../vendor/tools-core/tools-core.wasm", import.meta.url)));
await loadCore();

// The PDF drawing module and its fallback fonts, also committed under vendor/.
setDrawLoader(async (path) => new Uint8Array(readFileSync(new URL(`../../vendor/${path}`, import.meta.url))));
