# Tools core

The core of [Tools](https://github.com/c0d3h01/tools), written in Rust and
compiled to WebAssembly. Every tool that runs on the device calls into this
module, so files never leave the browser.

No outside code: every crate here depends only on other crates in this
workspace (`scripts/check-no-deps.mjs` enforces it in CI).

## Layout

| Path | What it is |
| --- | --- |
| `crates/<name>/` | One crate per library, package name `tools-<name>`. The workspace picks up every folder in `crates/` by itself. |
| `crates/data/` | Base64, JSON, CSV, file sniffing and ICO for the Files & data tools. |
| `crates/wasm/` | The modules the site loads: `abi.rs` (exports), `value.rs` (wire format), `ops.rs` (operation name to crate). Built three times: `basic` for every tool, `pdf` for drawing PDF pages, `ocr` for recognising text. |
| `js/tools-core.js` | The JavaScript side: loads the module and encodes calls. No dependencies. |
| `tests/*.test.mjs` | Node tests of the JavaScript side against the built module. |
| `scripts/` | CI helpers: dependency check, size check, packaging. |

## Build and test

```sh
cargo test --workspace                       # everything, natively
rustup target add wasm32-unknown-unknown     # once
node scripts/build-wasm.mjs                  # target/modules/: tools-core.wasm, tools-core-pdf.wasm, tools-core-ocr.wasm
node --test tests/*.test.mjs
node scripts/package.mjs                     # dist/: the modules, tools-core.js, manifest.json
```

Every push to `main` builds the modules in GitHub Actions and publishes
`dist/` to the `dist` branch, which the site pins by commit.

## Calling it

```js
import { init, call } from "./tools-core.js";
await init("/vendor/tools-core/tools-core.wasm");
const { text } = call("json.format", { text: '{"b":1}', indent: "2" });

// PDF pages come from their own module, loaded only where needed.
import { createCore } from "./tools-core.js";
const pdf = createCore();
await pdf.init("/vendor/tools-core/tools-core-pdf.wasm");
const { handle } = pdf.call("pdf.open", { bytes });
const page = pdf.call("pdf.render", { handle, page: 0, scale: 2 });

// So does text recognition. Load a language file once, then read pages.
const ocr = createCore();
await ocr.init("/vendor/tools-core/tools-core-ocr.wasm");
const eng = ocr.call("ocr.load", { bytes: engTraineddataGz });
const { text, blocks } = ocr.call("ocr.recognize", { handle: eng.handle, width: page.width, height: page.height, data: page.data });
```

Errors are thrown as `CoreError` with a stable `kind`; the site writes the
words people read.

## Licence

Apache 2.0, the same as Tools.
