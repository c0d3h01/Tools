//! The Format JSON tool. The fields are ordinary HTML that keeps what people
//! enter before this code loads; the island reads them when the tool runs.
use crate::icons::Icon;
use js_sys::Array;
use leptos::{html, prelude::*, web_sys};
use send_wrapper::SendWrapper;
use wasm_bindgen::{prelude::*, JsCast};

/// Long results are cut on screen, never in the download.
const SHOWN: u32 = 100_000;

#[derive(Clone)]
struct Done {
    text: SendWrapper<js_sys::JsString>,
    name: String,
    rows: [(&'static str, String); 4],
}

#[derive(Clone)]
enum State {
    Empty,
    Working,
    Done(Done),
    Failed(String),
}

/// As the rest of the site writes sizes: "94 B", "1.5 KB", "120 MB".
pub fn size(bytes: f64) -> String {
    if bytes < 1024.0 {
        return format!("{bytes} B");
    }
    let mut v = bytes / 1024.0;
    let mut unit = "KB";
    for next in ["MB", "GB"] {
        if v < 1024.0 {
            break;
        }
        v /= 1024.0;
        unit = next;
    }
    format!("{v:.*} {unit}", usize::from(v < 100.0))
}

/// 1234567 as "1,234,567".
pub fn grouped(n: f64) -> String {
    let digits = format!("{n:.0}");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "orders.json" becomes "orders-formatted.json".
pub fn output_name(input: Option<&str>, minified: bool) -> String {
    let stem = input.map_or("data", |n| n.rsplit_once('.').map_or(n, |(s, _)| s));
    format!("{stem}-{}.json", if minified { "min" } else { "formatted" })
}

fn checked(form: &web_sys::Element, selector: &str) -> bool {
    form.query_selector(selector).ok().flatten().is_some()
}

fn download(done: &Done) -> Result<(), JsValue> {
    let kind = web_sys::BlobPropertyBag::new();
    kind.set_type("application/json");
    let text: &JsValue = done.text.as_ref();
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&Array::of1(text), &kind)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let link: web_sys::HtmlAnchorElement = document().create_element("a")?.unchecked_into();
    link.set_href(&url);
    link.set_download(&done.name);
    link.click();
    set_timeout(
        move || drop(web_sys::Url::revoke_object_url(&url)),
        std::time::Duration::from_secs(10),
    );
    Ok(())
}

#[island]
pub fn FormatJson() -> impl IntoView {
    let form = NodeRef::<html::Form>::new();
    let file = NodeRef::<html::Input>::new();
    let text = NodeRef::<html::Textarea>::new();
    let state = RwSignal::new(State::Empty);
    let chosen = RwSignal::new(None::<(String, f64)>);
    let copied = RwSignal::new(false);
    let over = RwSignal::new(false);
    let worker = StoredValue::new_local(None::<web_sys::Worker>);
    let ready = StoredValue::new(false);
    let waiting = StoredValue::new(false);
    // What the running job was given, to name its result.
    let job = StoredValue::new((None::<String>, false));

    let first_file = move || file.get_untracked().and_then(|i| i.files()).and_then(|f| f.get(0));
    let note_file = move || {
        chosen.set(first_file().map(|f| (f.name(), f.size())));
        state.set(State::Empty);
    };

    let send = move || {
        let Some(f) = form.get_untracked() else { return };
        let source: JsValue = match first_file() {
            Some(picked) => {
                job.set_value((Some(picked.name()), false));
                picked.into()
            }
            None => {
                job.set_value((None, false));
                text.get_untracked().map(|t| t.value()).unwrap_or_default().into()
            }
        };
        let minify = checked(&f, "[value=minify]:checked");
        job.update_value(|j| j.1 = minify);
        let indent = ["4", "tab"]
            .into_iter()
            .find(|v| checked(&f, &format!("[value='{v}']:checked")))
            .unwrap_or("2");
        let request = Array::of4(&source, &minify.into(), &indent.into(), &checked(&f, "[name=sort]:checked").into());
        worker.with_value(|w| w.as_ref().map(|w| w.post_message(&request)));
    };
    let run = move || {
        state.set(State::Working);
        copied.set(false);
        if ready.get_value() {
            send();
        } else {
            waiting.set_value(true);
        }
    };
    // Trying another option updates a result that is already there.
    let changed = move |_| {
        if matches!(state.get_untracked(), State::Done(_)) {
            run();
        }
    };

    Effect::new(move |_| {
        let failed = move || {
            state.set(State::Failed(
                "The tool couldn't load. Check your connection, then reload the page.".into(),
            ))
        };
        let Some(url) = document().document_element().and_then(|e| e.get_attribute("data-json-worker")) else {
            return failed();
        };
        let options = web_sys::WorkerOptions::new();
        options.set_type(web_sys::WorkerType::Module);
        let Ok(w) = web_sys::Worker::new_with_options(&url, &options) else {
            return failed();
        };
        let on_message = Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            let Ok(reply) = e.data().dyn_into::<Array>() else {
                ready.set_value(true);
                if waiting.get_value() {
                    waiting.set_value(false);
                    send();
                }
                return;
            };
            if reply.get(0).is_falsy() {
                return state.set(State::Failed(reply.get(1).as_string().unwrap_or_default()));
            }
            let number = |i| reply.get(i).as_f64().unwrap_or_default();
            let (name, minified) = job.get_value();
            state.set(State::Done(Done {
                text: SendWrapper::new(reply.get(1).unchecked_into()),
                name: output_name(name.as_deref(), minified),
                rows: [
                    ("Before", size(number(4))),
                    ("After", size(number(5))),
                    ("Values", grouped(number(2))),
                    ("Depth", grouped(number(3))),
                ],
            }));
        });
        w.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        on_message.forget();
        let on_error = Closure::<dyn Fn()>::new(failed);
        w.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();
        worker.set_value(Some(w));
        // A file chosen before this code loaded.
        if first_file().is_some() {
            note_file();
        }
    });

    let clear_file = move |_| {
        if let Some(i) = file.get_untracked() {
            i.set_value("");
        }
        note_file();
        if let Some(t) = text.get_untracked() {
            let _ = t.focus();
        }
    };
    let drop_file = move |e: leptos::ev::DragEvent| {
        e.prevent_default();
        over.set(false);
        let files = e.data_transfer().and_then(|d| d.files()).filter(|f| f.length() > 0);
        if let (Some(files), Some(i)) = (files, file.get_untracked()) {
            i.set_files(Some(&files));
            note_file();
        }
    };
    let copy = move |done: &Done| {
        let promise = window().navigator().clipboard().write_text(&String::from(&*done.text));
        let ok = Closure::once(move |_: JsValue| {
            copied.set(true);
            set_timeout(move || copied.set(false), std::time::Duration::from_millis(1600));
        });
        let _ = promise.then(&ok);
        ok.forget();
    };

    view! {
        <form class="bench" node_ref=form on:submit=move |e| { e.prevent_default(); run(); }
            class:over=over on:dragover=move |e| { e.prevent_default(); over.set(true); } on:dragleave=move |_| over.set(false) on:drop=drop_file>
            <section class="pane" aria-labelledby="input-title">
                <h2 id="input-title">"Your JSON"</h2>
                <div class="pick" hidden=move || chosen.with(Option::is_some)>
                    <label class="button" for="file">"Choose a file"</label>
                    <input class="file-input" id="file" type="file" node_ref=file accept=".json,.geojson,.txt,application/json,text/plain" on:change=move |_| note_file() />
                    <span class="mute">"or drop one here. It is not uploaded."</span>
                </div>
                <div class="file" hidden=move || chosen.with(Option::is_none)>
                    <Icon name="file" />
                    <span><b>{move || chosen.get().map(|c| c.0)}</b><small>{move || chosen.get().map(|c| size(c.1))}</small></span>
                    <button class="icon-button" type="button" aria-label="Remove file" on:click=clear_file><Icon name="close" /></button>
                </div>
                <div class="field grow" hidden=move || chosen.with(Option::is_some)>
                    <label for="text">"Or paste JSON"</label>
                    <textarea id="text" node_ref=text spellcheck="false" autocapitalize="off" placeholder="{\"paste\": \"your JSON here\"}"></textarea>
                </div>
                <div class="options" on:change=changed>
                    <fieldset>
                        <legend>"Output"</legend>
                        <label class="choice"><input type="radio" name="mode" value="pretty" checked />"Readable"</label>
                        <label class="choice"><input type="radio" name="mode" value="minify" />"Smallest"</label>
                    </fieldset>
                    <fieldset class="indent">
                        <legend>"Indent"</legend>
                        <label class="choice"><input type="radio" name="indent" value="2" checked />"2 spaces"</label>
                        <label class="choice"><input type="radio" name="indent" value="4" />"4 spaces"</label>
                        <label class="choice"><input type="radio" name="indent" value="tab" />"Tabs"</label>
                    </fieldset>
                    <label class="check"><input type="checkbox" name="sort" />"Sort names A to Z"</label>
                </div>
                <button class="button main" type="submit">"Format JSON"</button>
            </section>
            <section class="pane result" aria-labelledby="result-title" aria-live="polite">
                <h2 id="result-title">"Result"</h2>
                {move || match state.get() {
                    State::Empty => view! { <p class="empty">"Your formatted JSON appears here."</p> }.into_any(),
                    State::Working => view! { <p class="empty">"Formatting…"</p> }.into_any(),
                    State::Failed(message) => view! { <p class="error" role="alert"><Icon name="warn" /><span>{message}</span></p> }.into_any(),
                    State::Done(done) => {
                        let shown = String::from(done.text.slice(0, SHOWN));
                        let cut = done.text.length() > SHOWN;
                        let (to_copy, to_save) = (done.clone(), done.clone());
                        view! {
                            <div class="result-head">
                                <p class="ok"><Icon name="check" />"Valid JSON"</p>
                                <button class="button" type="button" on:click=move |_| copy(&to_copy)>
                                    <Icon name="copy" />{move || if copied.get() { "Copied" } else { "Copy" }}
                                </button>
                                <button class="button main" type="button" on:click=move |_| drop(download(&to_save))><Icon name="down" />"Download"</button>
                            </div>
                            <pre tabindex="0" aria-label="Formatted JSON">{shown}</pre>
                            {cut.then(|| view! { <p class="mute">"This is the start of a long result. Copy and Download give you all of it."</p> })}
                            <dl>{done.rows.into_iter().map(|(k, v)| view! { <div><dt>{k}</dt><dd>{v}</dd></div> }).collect_view()}</dl>
                        }.into_any()
                    }
                }}
            </section>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_names_match_the_current_site() {
        assert_eq!([size(94.0), size(1536.0), size(125_829_120.0)], ["94 B", "1.5 KB", "120 MB"]);
        assert_eq!([grouped(7.0), grouped(1_234_567.0)], ["7", "1,234,567"]);
        assert_eq!(output_name(Some("x.json"), true), "x-min.json");
        assert_eq!(output_name(None, false), "data-formatted.json");
    }
}
