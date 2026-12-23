# The Rust site (proof)

The home page and Format JSON, built with [Leptos](https://leptos.dev) islands. Every other page still comes from Astro.

| Folder | What it holds |
| --- | --- |
| `app/` | The tool registry, search, page templates and the islands |
| `json-worker/` | Format JSON's engine, which runs in a Web Worker |
| `site/` | The builder: compiles the islands and writes each page as HTML |
| `assets/` | Styles, fonts and the small loader |

Pages are plain HTML made at build time. A tool page starts its islands at once; the home page downloads no WebAssembly until somebody reaches for search.

## Build and try it

```sh
npm run vendor && npx astro build
cd ui && WASM_OPT=/path/to/wasm-opt cargo run -p tools-site && cd ..
npx wrangler dev --assets ui/dist --port 8802
node ui/test.mjs
```

`wasm-opt` comes with [Binaryen](https://github.com/WebAssembly/binaryen). Without `WASM_OPT` the build works, and downloads are larger. Run the Rust tests with `cargo test --workspace --features tools-ui/ssr`.
