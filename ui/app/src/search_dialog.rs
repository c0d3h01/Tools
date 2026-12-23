//! Search from any page. The loader opens it with a `tools-search` event.
use crate::icons::Icon;
use crate::registry::Tool;
use crate::search::search;
use leptos::{ev, html, prelude::*};

const SHOWN: usize = 8;

fn option_id(tool: &Tool) -> String {
    format!("hit-{}", tool.id)
}

#[island]
pub fn Search() -> impl IntoView {
    let dialog = NodeRef::<html::Dialog>::new();
    let input = NodeRef::<html::Input>::new();
    let query = RwSignal::new(String::new());
    let at = RwSignal::new(0usize);
    let hits = Memo::new(move |_| search(&query.get()).into_iter().take(SHOWN).collect::<Vec<_>>());
    let active = move || hits.with(|h| h.get(at.get()).copied());

    Effect::new(move |_| {
        let handle = window_event_listener_untyped("tools-search", move |_| {
            let Some(d) = dialog.get_untracked() else { return };
            if d.open() {
                return d.close();
            }
            query.set(String::new());
            at.set(0);
            let _ = d.show_modal();
            if let Some(i) = input.get_untracked() {
                let _ = i.focus();
            }
        });
        on_cleanup(move || handle.remove());
    });
    let close = move || {
        if let Some(d) = dialog.get_untracked() {
            d.close();
        }
    };
    // The backdrop is the dialog itself; everything else is inside it.
    let on_backdrop = move |e: ev::MouseEvent| {
        if event_target::<leptos::web_sys::Element>(&e).tag_name() == "DIALOG" {
            close();
        }
    };
    let on_key = move |e: ev::KeyboardEvent| {
        let count = hits.with(Vec::len);
        match e.key().as_str() {
            "ArrowDown" if count > 0 => at.update(|i| *i = (*i + 1) % count),
            "ArrowUp" if count > 0 => at.update(|i| *i = (*i + count - 1) % count),
            "Enter" => {
                if let Some(t) = active() {
                    let _ = window().location().set_href(&format!("/tools/{}/", t.id));
                }
            }
            _ => return,
        }
        e.prevent_default();
    };

    view! {
        <dialog class="search" node_ref=dialog aria-label="Search tools"
            on:click=on_backdrop>
            <div class="search-field">
                <Icon name="search" />
                <input type="search" node_ref=input aria-label="Search tools" placeholder="What do you want to do?"
                    role="combobox" aria-expanded="true" aria-controls="hits" aria-autocomplete="list" autocomplete="off" spellcheck="false"
                    aria-activedescendant=move || active().map(option_id)
                    prop:value=query on:input=move |e| { query.set(event_target_value(&e)); at.set(0); } on:keydown=on_key />
                <button class="icon-button" type="button" aria-label="Close search" on:click=move |_| close()><Icon name="close" /></button>
            </div>
            <div class="hits" id="hits" role="listbox" aria-label="Tools">
                <For each=move || hits.get() key=|t| t.id let:tool>
                    <a id=option_id(tool) role="option" tabindex="-1" href=format!("/tools/{}/", tool.id)
                        aria-selected=move || if active() == Some(tool) { "true" } else { "false" }>
                        <b>{tool.name}</b><small>{tool.runs.label()}</small><span>{tool.line}</span>
                    </a>
                </For>
            </div>
            <p class="none" role="status">{move || hits.with(Vec::is_empty).then_some("No tool matches that. Try what you want to do, like “shrink” or “join”.")}</p>
        </dialog>
    }
}
