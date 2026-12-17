//! The native editor: a transparent textarea over a painted overlay.
//!
//! The textarea owns the caret, the selection and the scrolling; the overlay underneath
//! paints the tokens, the gutter and the diff/search decorations. Every change funnels
//! through [`EditorController::render`], which rebuilds the overlay HTML in one pass.

use leptos::html::{Div, Input, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};
use web_sys::KeyboardEvent;

use crate::i18n::*;

use super::controller::{EditorController, EditorState};
use super::highlights::EditorHighlight;

#[component]
pub fn CodeEditor(
    element_id: String,
    #[prop(optional)] class_name: String,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    lang: ReadSignal<String>,
    #[prop(optional)] hidden: Option<Box<dyn Fn() -> bool + Send + Sync + 'static>>,
    #[prop(optional)] read_only: bool,
    #[prop(optional)] placeholder: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
    /// Marks painted over the document (the compare page's diff decoration). The caller
    /// owns their lifecycle: an edit is its own signal to clear them.
    #[prop(optional)]
    highlights: Option<ReadSignal<Vec<EditorHighlight>>>,
    /// Kept for the old JS editor's contract: the native editor exists from the first
    /// render, so there is nothing to initialise.
    #[prop(optional)]
    init_on_mount: bool,
) -> impl IntoView {
    let _ = init_on_mount;
    let i18n = use_i18n();

    let root_ref = NodeRef::<Div>::new();
    let lines_ref = NodeRef::<Div>::new();
    let textarea_ref = NodeRef::<Textarea>::new();
    let search_input_ref = NodeRef::<Input>::new();

    let state =
        Arc::new(Mutex::new(EditorState::new(&value.get_untracked(), &lang.get_untracked(), read_only)));
    let controller = EditorController::new(state.clone(), lines_ref, textarea_ref, root_ref);

    let (search_open, set_search_open) = signal(false);
    // `(active, total)` of the search, `(0, 0)` when nothing matches.
    let (search_count, set_search_count) = signal((0usize, 0usize));

    let placeholder_memo = Memo::new(move |_| match &placeholder {
        Some(placeholder) => placeholder(),
        None => String::new(),
    });

    // The whole edit funnel: read the textarea, refresh the model, echo to the signal,
    // re-run an active search and repaint. `set_text` is a no-op when the text did not
    // change, so the `compositionend` and the `input` that follows it cannot double-apply.
    let commit = {
        let controller = controller.clone();
        let state = state.clone();
        UnsyncCallback::new(move |()| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let text = textarea.value();
            controller.set_text(&text);
            set_value.set(text);

            let query = state.lock().unwrap().query.clone();
            if !query.is_empty() {
                controller.run_search(&query);
                set_search_count.set(controller.search_stats());
            }
            controller.render();
        })
    };

    let on_input = {
        let state = state.clone();
        move |_ev| {
            // Mid-composition the textarea value is not yet the final text; applying it
            // would reset the IME. The final text lands with `compositionend`.
            if state.lock().unwrap().composing {
                return;
            }
            commit.run(());
        }
    };

    let on_scroll = {
        let controller = controller.clone();
        move |_ev| controller.sync_scroll()
    };

    let open_search = {
        let controller = controller.clone();
        UnsyncCallback::new(move |()| {
            set_search_open.set(true);
            set_search_count.set(controller.search_stats());
            if let Some(input) = search_input_ref.get_untracked() {
                let _ = input.focus();
            }
        })
    };

    let close_search = {
        let controller = controller.clone();
        UnsyncCallback::new(move |()| {
            set_search_open.set(false);
            controller.run_search("");
            set_search_count.set((0, 0));
            controller.render();
            if let Some(textarea) = textarea_ref.get_untracked() {
                let _ = textarea.focus();
            }
        })
    };

    let navigate = {
        let controller = controller.clone();
        UnsyncCallback::new(move |delta: isize| {
            controller.goto_match(delta);
            set_search_count.set(controller.search_stats());
        })
    };

    let on_search_input = {
        let controller = controller.clone();
        UnsyncCallback::new(move |()| {
            let Some(input) = search_input_ref.get_untracked() else { return };
            controller.run_search(&input.value());
            set_search_count.set(controller.search_stats());
            controller.render();
        })
    };

    let on_keydown = {
        let navigate = navigate.clone();
        let close_search = close_search.clone();
        move |ev: KeyboardEvent| {
            if ev.ctrl_key() && matches!(ev.key().as_str(), "f" | "F") {
                ev.prevent_default();
                open_search.run(());
            } else if ev.key().as_str() == "F3" {
                ev.prevent_default();
                navigate.run(if ev.shift_key() { -1 } else { 1 });
            } else if ev.key().as_str() == "Escape" {
                ev.prevent_default();
                close_search.run(());
            }
        }
    };

    let on_search_keydown = UnsyncCallback::new(move |ev: KeyboardEvent| {
        if ev.key().as_str() == "Enter" {
            ev.prevent_default();
            navigate.run(if ev.shift_key() { -1 } else { 1 });
        } else if ev.key().as_str() == "Escape" {
            ev.prevent_default();
            close_search.run(());
        }
    });

    // Mount plus every external change of `value`: the echo of our own `set_value` is
    // skipped (the model already holds it), everything else is pushed into the editor.
    {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            if textarea_ref.get().is_none() {
                return;
            }
            let next = value.get();
            if state.lock().unwrap().composing {
                return;
            }
            if next == state.lock().unwrap().model.text() {
                return;
            }
            if let Some(textarea) = textarea_ref.get_untracked() {
                if textarea.value() != next {
                    let _ = textarea.set_value(&next);
                }
            }
            controller.set_text(&next);

            let query = state.lock().unwrap().query.clone();
            if !query.is_empty() {
                controller.run_search(&query);
                set_search_count.set(controller.search_stats());
            }
            controller.render();
        });
    }

    {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            let lang = lang.get();
            if lang == state.lock().unwrap().lang {
                return;
            }
            state.lock().unwrap().lang = lang;
            controller.render();
        });
    }

    if let Some(highlights) = highlights {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            let highlights = highlights.get();
            state.lock().unwrap().highlights = highlights;
            controller.render();
        });
    }

    view! {
        <div id={element_id} node_ref=root_ref
            class={format!("ce-root w-full bg-surface {}", class_name)}
            class:hidden={move || hidden.as_ref().map(|v| v()).unwrap_or_default()}
        >
            <div class="ce-lines" node_ref=lines_ref></div>

            <textarea
                class="ce-textarea"
                node_ref=textarea_ref
                wrap="off"
                readonly={read_only}
                placeholder={move || placeholder_memo.get()}
                on:input=on_input
                on:compositionstart={
                    let state = state.clone();
                    move |_ev| state.lock().unwrap().composing = true
                }
                on:compositionend={
                    let state = state.clone();
                    move |_ev| {
                        state.lock().unwrap().composing = false;
                        commit.run(());
                    }
                }
                on:scroll=on_scroll
                on:keydown=on_keydown
            />

            <Show when=move || search_open.get()>
                <div class="ce-search">
                    <input
                        class="ce-search-input"
                        node_ref=search_input_ref
                        type="text"
                        placeholder=move || t_string!(i18n, code_editor_search_placeholder).to_owned()
                        on:input=move |_ev| on_search_input.run(())
                        on:keydown=move |ev| on_search_keydown.run(ev)
                    />
                    <span class="ce-search-count">
                        {move || match search_count.get() {
                            (0, 0) => String::new(),
                            (active, total) => format!("{active}/{total}"),
                        }}
                    </span>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_prev).to_owned()
                        title=move || t_string!(i18n, code_editor_search_prev).to_owned()
                        on:click=move |_| navigate.run(-1)
                    >"‹"</button>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_next).to_owned()
                        title=move || t_string!(i18n, code_editor_search_next).to_owned()
                        on:click=move |_| navigate.run(1)
                    >"›"</button>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_close).to_owned()
                        title=move || t_string!(i18n, code_editor_search_close).to_owned()
                        on:click=move |_| close_search.run(())
                    >"×"</button>
                </div>
            </Show>
        </div>
    }
}
