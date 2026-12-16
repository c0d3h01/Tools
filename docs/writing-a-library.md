# Writing a library crate

Every library in `crates/` is written from scratch for Tools. Read this before adding or changing one.

- **No outside crates.** `[dependencies]` may list only other `tools-*` crates in this workspace. No dev-dependencies from crates.io either. Write your own PRNG for randomized tests (xorshift/splitmix is fine).
- **Runs in WebAssembly.** The crates are compiled to `wasm32-unknown-unknown` by GitHub. Library code must not use files, threads, clocks, environment variables, process, or networking. Plain `std` collections and `alloc` are fine. No `unsafe` (forbidden in each crate's lints).
- **Never panic on bad input.** Every parser/decoder takes untrusted bytes. Return `Result` with a crate `Error` type that implements `Display` with a plain-words message and `std::error::Error`. No `unwrap`/`expect`/indexing that can panic on input-derived values; use checked arithmetic for sizes. Put limits on allocations (dimensions, decompressed sizes, recursion depth) so a tiny hostile file can't exhaust memory or the stack.
- **Design note first.** Before code, write `crates/<name>/DESIGN.md`: what the crate does and doesn't do, the public API, the data structures and algorithms chosen and why (with complexity), how bad input is handled, and the test plan. Keep it accurate after the code is written.
- **Docs.** Every public item has a doc comment. Crate-level `//!` doc with a short example.
- **Tests.** Unit tests in the module, integration tests in `crates/<name>/tests/`. Use known-answer vectors from the relevant standard, round-trip tests with randomized inputs, edge cases, and malformed-input tests (truncated, corrupted, huge declared sizes) that must return `Err`, never panic or hang. Fixtures go in `crates/<name>/tests/data/`, each small (under ~200 KB). Tests must pass on a machine with only Rust installed.
- **Oracles for checking, not shipping.** Python, image converters and PDF renderers can serve as oracles. Use them to generate fixtures and to cross-check your output while developing, and commit the fixtures and expected results. Never require them in `cargo test`.
- **Quality gate** before you say you're done: `cargo fmt -p tools-<name>`, `cargo clippy -p tools-<name> --all-targets -- -D warnings`, `cargo test -p tools-<name>` (and `--release` once for speed-sensitive code) all clean.
- **Edition 2021**, licence Apache-2.0. Add `[lints.rust] unsafe_code = "forbid"` and `missing_docs = "warn"` to the crate's Cargo.toml. Don't name other products or projects as references in code, docs or comments (standards like RFC 1951 or ISO 32000 are fine to cite).
- **One commit per library change**, with an imperative subject and a short body saying why.
