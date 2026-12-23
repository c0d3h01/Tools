//! Page templates. These run only at build time and become plain HTML, so
//! text and links work before any WebAssembly loads.
use crate::format_json::FormatJson;
use crate::icons::Icon;
use crate::registry::{Category, Runs, Tool, TOOLS};
use crate::search_dialog::Search;
use leptos::prelude::*;

pub const SITE: &str = "https://tools.harshalsawant.com";
/// How many tools a category shows on the home page.
const PREVIEW: usize = 6;

/// Addresses of built files, whose folder is named after their contents.
#[derive(Clone, Default)]
pub struct Assets {
    /// For example `/_ui/1a2b3c4d`.
    pub base: String,
}

pub struct Page {
    pub path: String,
    pub title: String,
    pub description: String,
    pub json_ld: String,
    /// Load the islands at once, rather than when somebody reaches for one.
    pub eager: bool,
}

pub fn home() -> (Page, AnyView) {
    let count = TOOLS.len();
    let page = Page {
        path: "/".into(),
        title: "Tools: free tools for files, images and data".into(),
        description: format!("{count} free PDF, image and file tools that run in your browser. No account, no ads, no tracking."),
        json_ld: format!(
            r#"{{"@context":"https://schema.org","@type":"WebApplication","name":"Tools","url":"{SITE}/","applicationCategory":"UtilitiesApplication","operatingSystem":"Any (web browser)","offers":{{"@type":"Offer","price":"0","priceCurrency":"USD"}}}}"#
        ),
        eager: false,
    };
    let body = view! {
        <h1>"Free tools for files, images and data"</h1>
        <button class="find find-big" type="button" data-search><Icon name="search" /><span>"What do you want to do?"</span><kbd>"Ctrl K"</kbd></button>
        {Category::ALL.into_iter().map(|c| {
            let total = c.tools().count();
            view! {
                <section class="category" id=c.id()>
                    <div><h2><Icon name=c.id() />{c.name()}</h2><p class="mute">{c.blurb()}</p></div>
                    <div>
                        <ul class="rows">{c.tools().take(PREVIEW).map(row).collect_view()}</ul>
                        {(total > PREVIEW).then(|| view! {
                            <details><summary>{format!("Show {} more", total - PREVIEW)}</summary>
                                <ul class="rows">{c.tools().skip(PREVIEW).map(row).collect_view()}</ul></details>
                        })}
                    </div>
                </section>
            }
        }).collect_view()}
    };
    (page, body.into_any())
}

fn row(t: &'static Tool) -> impl IntoView {
    view! {
        <li><a href=format!("/tools/{}/", t.id)><b>{t.name}</b><span>{t.line}{(t.runs == Runs::Server).then_some(" Uses our server.")}</span></a></li>
    }
}

/// The one template every tool page uses.
pub fn tool_page(tool: &'static Tool, form: AnyView, how: &[&'static str]) -> (Page, AnyView) {
    let page = Page {
        path: format!("/tools/{}/", tool.id),
        title: format!("{} · Tools", tool.name),
        description: format!("{} {}. Free, with no account.", tool.line, tool.runs.label()),
        json_ld: format!(
            r#"{{"@context":"https://schema.org","@type":"SoftwareApplication","name":"{} · Tools","url":"{SITE}/tools/{}/","applicationCategory":"UtilitiesApplication","operatingSystem":"Any (web browser)","offers":{{"@type":"Offer","price":"0","priceCurrency":"USD"}}}}"#,
            tool.name, tool.id
        ),
        eager: true,
    };
    let related = tool.category.tools().filter(|t| t.id != tool.id);
    let body = view! {
        <p class="crumbs"><a href="/">"Home"</a>" / "<a href=format!("/#{}", tool.category.id())>{tool.category.name()}</a></p>
        <header class="tool-head">
            <div><h1>{tool.name}</h1><p class="mute">{tool.line}</p></div>
            <p class="runs"><Icon name=if tool.runs == Runs::Device { "device" } else { "server" } />{tool.runs.label()}</p>
        </header>
        {form}
        <div class="after">
            <section><h2>{format!("How to use {}", tool.name)}</h2><ol>{how.iter().map(|s| view! { <li>{*s}</li> }).collect_view()}</ol></section>
            <section><h2>{format!("More in {}", tool.category.name())}</h2><ul class="rows">{related.map(row).collect_view()}</ul></section>
        </div>
    };
    (page, body.into_any())
}

pub fn format_json() -> (Page, AnyView) {
    let tool = crate::registry::tool("format-json").expect("in the registry");
    tool_page(
        tool,
        view! { <FormatJson /> }.into_any(),
        &[
            "Choose a JSON file, or paste your JSON.",
            "Pick Readable to add line breaks, or Smallest to remove them.",
            "Press Format JSON, then copy or download the result. If something is wrong, you see the exact line.",
        ],
    )
}

fn sidebar(path: &str) -> impl IntoView {
    let current = TOOLS.iter().find(|t| path == format!("/tools/{}/", t.id));
    view! {
        <nav class="sidebar" id="menu" popover aria-label="Tools">
            <a href="/" aria-current=(path == "/").then_some("page")><Icon name="home" />"Home"</a>
            <h2>"Categories"</h2>
            {Category::ALL.into_iter().map(|c| view! {
                <a href=format!("/#{}", c.id())><Icon name=c.id() />{c.name()}<small>{c.tools().count()}</small></a>
                {current.filter(|t| t.category == c).map(|now| view! {
                    <div class="neighbours">{c.tools().map(|t| view! {
                        <a href=format!("/tools/{}/", t.id) aria-current=(t.id == now.id).then_some("page")>{t.name}</a>
                    }).collect_view()}</div>
                })}
            }).collect_view()}
        </nav>
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// Written as text, because the view macro has no `property` or `as` attribute.
fn head(page: &Page, base: &str, styles: &str, early_script: &str, csp: &str) -> String {
    let (title, description, canonical, json_ld) = (
        escape(&page.title),
        escape(&page.description),
        format!("{SITE}{}", page.path),
        &page.json_ld,
    );
    let font = |weight: u16| {
        format!(r#"<link rel="preload" href="{base}/ibm-plex-sans-latin-{weight}-normal.woff2" as="font" type="font/woff2" crossorigin>"#)
    };
    format!(
        r#"<meta charset="utf-8"><meta http-equiv="content-security-policy" content="{csp}"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><meta name="description" content="{description}"><link rel="canonical" href="{canonical}">
<link rel="icon" href="/favicon.svg" type="image/svg+xml"><link rel="apple-touch-icon" href="/apple-touch-icon.png"><link rel="manifest" href="/manifest.webmanifest">
<meta property="og:type" content="website"><meta property="og:site_name" content="Tools"><meta property="og:title" content="{title}"><meta property="og:description" content="{description}"><meta property="og:url" content="{canonical}"><meta property="og:image" content="{SITE}/og.png"><meta name="twitter:card" content="summary_large_image">
<script>{early_script}</script><style>{styles}</style>{}{}<script type="module" src="{base}/loader.js"></script><script type="application/ld+json">{json_ld}</script>"#,
        font(400),
        font(600)
    )
}

/// A whole document. `styles` goes inline, so the first paint waits for one
/// file. `early_script` sets the theme and holds early clicks.
pub fn document(page: Page, body: AnyView, assets: Assets, styles: &str, early_script: &str, csp: &str) -> impl IntoView {
    let head = head(&page, &assets.base, styles, early_script, csp);
    let base = assets.base;
    view! {
        <html lang="en" data-ui=base.clone() data-json-worker=format!("{base}/json-worker.js") data-eager=page.eager.then_some("")>
            <head inner_html=head></head>
            <body>
                <a class="skip" href="#main">"Skip to content"</a>
                <header class="topbar">
                    <button class="icon-button menu-button" type="button" popovertarget="menu" aria-label="Menu"><Icon name="menu" /></button>
                    <a class="brand" href="/"><svg viewBox="0 0 64 64" aria-hidden="true"><rect class="tile" width="64" height="64" rx="15" /><path class="mark" fill-rule="evenodd" d="M12 13H52V24H12ZM26.5 26H37.5V51H26.5ZM31 29.5H37.5V31.5H31ZM34 34H37.5V35.5H34ZM31 38H37.5V40H31ZM34 42.5H37.5V44H34ZM31 46.5H37.5V48.5H31Z" /></svg>"Tools"</a>
                    <button class="find" type="button" data-search aria-label="Search tools"><Icon name="search" /><span>"Search tools"</span><kbd>"Ctrl K"</kbd></button>
                    <button class="icon-button" type="button" data-theme-toggle aria-label="Switch between light and dark"><Icon name="moon" /></button>
                </header>
                <div class="shell">
                    {sidebar(&page.path)}
                    <main id="main">
                        {body}
                        <footer><a href="/privacy/">"Privacy"</a><a href="/developers/">"Add Tools to your app"</a><a href="/about/">"About"</a><a href="https://github.com/c0d3h01/tools">"Source code"</a><a href="https://github.com/c0d3h01/tools/issues/new/choose">"Report a problem"</a></footer>
                    </main>
                </div>
                <Search />
            </body>
        </html>
    }
}
