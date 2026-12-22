# Tools core

The core of Tools, written in Rust and compiled to WebAssembly. Every tool
that runs on the device calls into it, so files never leave the browser.

No outside code: every crate here depends only on other crates in this
workspace (`scripts/check-no-deps.mjs` enforces it on every change).

## Layout

| Path | What it is |
| --- | --- |
| `crates/<name>/` | One crate per library, package name `tools-<name>`. The workspace picks up every folder in `crates/` by itself. |
| `crates/data/` | Base64, JSON, CSV, file sniffing and ICO for the Files & data tools. |
| `crates/editor/` | The geometry behind the interactive editors: grabbing, moving, sizing and drawing areas. |
| `crates/wasm/` | The modules the site loads: `abi.rs` (exports), `value.rs` (wire format), `ops.rs` (operation name to crate). Built three times: `basic` for every tool, `pdf` for drawing PDF pages, `ocr` for recognising text. |
| `js/tools-core.js` | The JavaScript side: loads the module and encodes calls. No dependencies. |
| `tests/*.test.mjs` | Node tests of the JavaScript side against the built module. |
| `modules/` | The built modules the site ships, and `manifest.json`, which records the source they came from. Committed, so the site builds without Rust. |
| `scripts/` | The build, and helpers for the checks: dependency check, size check, source fingerprint. |

## Build and test

Run these from the repository root. `rust-toolchain.toml` pins the compiler, and rustup installs it on first use.

```sh
npm run core:build   # rebuild core/modules after changing anything here
npm run core:test    # native tests, then the JavaScript side against the modules
npm run core:lint    # dependency check, rustfmt, clippy
```

Commit the rebuilt `modules/` with the source change. Two checks keep them together:

- `npm test` compares a fingerprint of the source with the one in `manifest.json`. It needs no Rust.
- `npm run verify` rebuilds the modules and compares them byte for byte. The build is reproducible, so every machine should produce the same files.

If two branches both change the core, don't merge the `.wasm` files by hand: merge the source, then run `npm run core:build`.

## Calling it

```js
import { init, call } from "./tools-core.js";
await init("/tools-core.wasm");
const { text } = call("json.format", { text: '{"b":1}', indent: "2" });

// PDF pages come from their own module, loaded only where needed.
import { createCore } from "./tools-core.js";
const pdf = createCore();
await pdf.init("/tools-core-pdf.wasm");
const { handle } = pdf.call("pdf.open", { bytes });
const page = pdf.call("pdf.render", { handle, page: 0, scale: 2 });

// So does text recognition. Load a language file once, then read pages.
const ocr = createCore();
await ocr.init("/tools-core-ocr.wasm");
const eng = ocr.call("ocr.load", { bytes: engTraineddataGz });
const { text, blocks } = ocr.call("ocr.recognize", { handle: eng.handle, width: page.width, height: page.height, data: page.data });
```

Errors are thrown as `CoreError` with a stable `kind`; the site writes the
words people read.

## Licence

Apache 2.0, the same as Tools.
