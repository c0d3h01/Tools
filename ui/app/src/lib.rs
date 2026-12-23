//! The Tools site: a registry of tools, page templates that become plain HTML
//! at build time, and islands that add the interactive parts in the browser.
pub mod format_json;
pub mod icons;
pub mod page;
pub mod registry;
pub mod search;
pub mod search_dialog;

#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    leptos::mount::hydrate_islands();
}
