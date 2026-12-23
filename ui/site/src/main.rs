//! Builds the site into `ui/dist`: compiles the islands to WebAssembly, then
//! writes each page as HTML. Pages that haven't moved yet are copied from the
//! Astro build in `dist`, so every address keeps working.
//!
//!     npx astro build && cd ui && cargo run --release -p tools-site
use hydration_context::SsrSharedContext;
use leptos::prelude::{Owner, RenderHtml};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, sync::Arc};
use tools_crypto::{to_hex, Sha256};
use tools_ui::page::{self, Assets};
use wasm_bindgen_cli_support::Bindgen;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn run(command: &mut Command) -> Result {
    let status = command.status().map_err(|e| format!("{command:?} didn't start: {e}"))?;
    status.success().then_some(()).ok_or_else(|| format!("{command:?} failed").into())
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().as_ref().to_vec()
}

/// A Content Security Policy source for one inline script or style.
fn csp_hash(text: &str) -> String {
    format!("'sha256-{}'", tools_data::base64::encode(&sha256(text.as_bytes()), 0))
}

/// Compiles the browser code into `out`: `ui.js` with the islands, `json.js`
/// with Format JSON's engine, and the files they load.
fn browser_code(ui: &Path, out: &Path) -> Result {
    // Panic text is unreadable to visitors and adds to every download.
    run(Command::new("cargo").current_dir(ui).args([
        "build",
        "--profile",
        "wasm",
        "--locked",
        "--target",
        "wasm32-unknown-unknown",
        "-p",
        "tools-ui",
        "-p",
        "tools-json-worker",
        "--features",
        "tools-ui/hydrate",
    ]))?;
    let built = ui.join("target/wasm32-unknown-unknown/wasm");
    for (name, module) in [("ui", "tools_ui.wasm"), ("json", "tools_json_worker.wasm")] {
        Bindgen::new()
            .input_path(built.join(module))
            .out_name(name)
            .web(true)?
            .typescript(false)
            .omit_default_module_path(false)
            .generate(out)?;
        let wasm = out.join(format!("{name}_bg.wasm"));
        match env::var("WASM_OPT") {
            Ok(tool) => run(Command::new(tool)
                .args(["-Oz", "--strip-debug", "--strip-producers", "--strip-target-features"])
                .arg(&wasm)
                .arg("-o")
                .arg(&wasm))?,
            Err(_) => println!("WASM_OPT is not set, so {name} is larger than it could be."),
        }
    }
    Ok(())
}

fn main() -> Result {
    let ui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize()?;
    let old = ui.join("../dist");
    if !old.join("index.html").exists() {
        return Err("The current site isn't built. Run `npx astro build` first.".into());
    }
    let staging = ui.join("target/browser");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    browser_code(&ui, &staging)?;
    for dir in ["assets", "assets/fonts"] {
        for entry in fs::read_dir(ui.join(dir))? {
            let path = entry?.path();
            if path.is_file() && !path.ends_with("site.css") && !path.ends_with("early.js") {
                fs::copy(&path, staging.join(path.file_name().ok_or("no file name")?))?;
            }
        }
    }

    // The folder's name changes with its contents, so browsers can keep it.
    let mut files: Vec<PathBuf> = fs::read_dir(&staging)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<_>>()?;
    files.sort();
    let mut all = Vec::new();
    for f in &files {
        all.extend(f.file_name().ok_or("no file name")?.as_encoded_bytes());
        all.extend(sha256(&fs::read(f)?));
    }
    let base = format!("/_ui/{}", &to_hex(&sha256(&all))[..12]);

    let dist = ui.join("dist");
    let _ = fs::remove_dir_all(&dist);
    run(Command::new("cp").arg("-R").arg(&old).arg(&dist))?;
    fs::create_dir_all(dist.join("_ui"))?;
    fs::rename(&staging, dist.join(&base[1..]))?;

    let styles = fs::read_to_string(ui.join("assets/site.css"))?.replace("BASE", &base);
    // The comment on the first line is for people who read the source.
    let styles = styles.lines().skip(1).collect::<String>();
    let early = fs::read_to_string(ui.join("assets/early.js"))?;
    let early: &'static str = early.trim().to_string().leak();
    let csp = format!(
        "default-src 'self'; base-uri 'self'; object-src 'none'; form-action 'self'; img-src 'self' data: blob:; connect-src 'self'; worker-src 'self'; frame-src 'none'; script-src 'self' 'wasm-unsafe-eval' {}; style-src 'self' {}",
        csp_hash(early),
        csp_hash(&styles)
    );

    for make in [page::home, page::format_json] {
        // Tells Leptos that only islands start in the browser.
        let owner = Owner::new_root(Some(Arc::new(SsrSharedContext::new_islands())));
        let (path, html) = owner.with(|| {
            let (page, body) = make();
            let path = page.path.clone();
            (
                path,
                page::document(page, body, Assets { base: base.clone() }, &styles, early, &csp).to_html(),
            )
        });
        let file = dist.join(path.trim_start_matches('/')).join("index.html");
        fs::write(&file, format!("<!DOCTYPE html>{html}"))?;
        println!("{path} {} bytes", html.len());
    }
    let headers = dist.join("_headers");
    let rules = fs::read_to_string(&headers)?;
    fs::write(
        headers,
        format!("{rules}\n/_ui/*\n  Cache-Control: public, max-age=31536000, immutable\n"),
    )?;
    println!("Built {}", dist.display());
    Ok(())
}
