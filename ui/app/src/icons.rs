//! The one icon set: 24 by 24 outlines, 1.7 thick with round ends.
use leptos::prelude::*;

pub fn path(name: &str) -> &'static str {
    match name {
        "search" => r#"<circle cx="11" cy="11" r="6.5"/><path d="M16 16l5 5"/>"#,
        "menu" => r#"<path d="M4 7h16M4 12h16M4 17h16"/>"#,
        "close" => r#"<path d="M5 5l14 14M19 5L5 19"/>"#,
        "home" => r#"<path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z"/>"#,
        "moon" => r#"<path d="M20 15A8 8 0 0 1 9 4a8 8 0 1 0 11 11z"/>"#,
        "device" => r#"<path d="M5 5h14v10H5zM2.5 19h19"/>"#,
        "server" => r#"<path d="M4 4h16v7H4zM4 13h16v7H4zM8 7.5h.01M8 16.5h.01"/>"#,
        "file" => r#"<path d="M6 3h8l4 4v14H6zM14 3v4h4"/>"#,
        "check" => r#"<path d="M4 12.5l5 5L20 6.5"/>"#,
        "down" => r#"<path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/>"#,
        "copy" => r#"<path d="M8 8h12v12H8zM4 16V4h12"/>"#,
        "warn" => r#"<path d="M12 4l9 16H3zM12 10v4M12 17h.01"/>"#,
        "organize" => r#"<path d="M4 4h10v13H4zM10 20h10V7"/>"#,
        "edit" => r#"<path d="M4 20l1-4.5L16 4.500l3.500 3.500L8.500 19z"/>"#,
        "convert" => r#"<path d="M4 8h14M14 4l4 4-4 4M20 16H6M10 12l-4 4 4 4"/>"#,
        "images" => r#"<path d="M4 5h16v14H4zM4 16l5-5 4 4 2.500-2.500L20 17M15.500 9h.01"/>"#,
        "optimize" => r#"<path d="M12 3v6M9 6.500L12 9.500l3-3M12 21v-6M9 17.500l3-3 3 3M4 12h16"/>"#,
        "security" => r#"<path d="M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3"/>"#,
        "files" => r#"<path d="M9 4c-3 0-2 3-2 5s-1 3-3 3c2 0 3 1 3 3s-1 5 2 5M15 4c3 0 2 3 2 5s1 3 3 3c-2 0-3 1-3 3s1 5-2 5"/>"#,
        _ => "",
    }
}

#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    view! { <svg class="icon" viewBox="0 0 24 24" aria-hidden="true" inner_html=path(name)></svg> }
}
