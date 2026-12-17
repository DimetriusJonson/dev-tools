//! The native editor: a transparent textarea over a painted overlay.
//!
//! The textarea owns the caret, the selection and the scrolling; the overlay underneath
//! paints the tokens, the gutter and the diff/search decorations. Every change funnels
//! through [`EditorController::render`], which rebuilds the overlay HTML in one pass.

use leptos::html::{Div, Input, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};
use web_sys::wasm_bindgen::JsCast;
use web_sys::{ClipboardEvent, Element, KeyboardEvent, MouseEvent};

use crate::i18n::*;

use super::controller::{EditorController, EditorState};
use super::fold;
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
    let fold_layer_ref = NodeRef::<Div>::new();
    let search_input_ref = NodeRef::<Input>::new();

    let state =
        Arc::new(Mutex::new(EditorState::new(&value.get_untracked(), &lang.get_untracked(), read_only)));
    let controller = EditorController::new(
        state.clone(),
        lines_ref,
        textarea_ref,
        root_ref,
        fold_layer_ref,
    );

    let (search_open, set_search_open) = signal(false);
    // `(active, total)` of the search, `(0, 0)` when nothing matches.
    let (search_count, set_search_count) = signal((0usize, 0usize));

    let placeholder_memo = Memo::new(move |_| match &placeholder {
        Some(placeholder) => placeholder(),
        None => String::new(),
    });

    // The whole edit funnel: read the textarea, map the edited view back to the document,
    // refresh the model, echo to the signal and repaint. `set_text` is a no-op when the
    // text did not change, so the `compositionend` and the `input` that follows it cannot
    // double-apply.
    let commit = {
        let controller = controller.clone();
        let state = state.clone();
        UnsyncCallback::new(move |()| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let view = textarea.value();

            // The textarea holds the view: with collapsed folds its value carries the
            // marker lines, spliced back into the document here. An edit that broke the
            // marker structure takes the text as-is and unfolds everything.
            let doc = {
                let mut state = state.lock().unwrap();
                if fold::any_collapsed(&state.folds) {
                    match fold::expand(&state.model, &state.folds, &view) {
                        Some(doc) => doc,
                        None => {
                            for f in &mut state.folds {
                                f.collapsed = false;
                            }
                            view.to_owned()
                        }
                    }
                } else {
                    view
                }
            };

            controller.set_text(&doc);
            set_value.set(doc);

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

    // The fold buttons are painted by the controller, so their clicks are delegated:
    // the layer holds nothing but `button.ce-fold-btn`, each carrying its fold's start
    // line in `data-start`.
    let on_fold_click = {
        let controller = controller.clone();
        move |ev: MouseEvent| {
            let Some(target) = ev.target() else { return };
            let Some(element) = target.dyn_ref::<Element>() else { return };
            let Some(button) = element.closest("button.ce-fold-btn").ok().flatten() else {
                return;
            };
            let Some(start) =
                button.get_attribute("data-start").and_then(|start| start.parse::<usize>().ok())
            else {
                return;
            };
            ev.stop_propagation();
            controller.toggle_fold(start);
        }
    };

    // The textarea's value is the collapsed view: a copy or cut taken from it would
    // carry the marker lines and drop the hidden lines. Both handlers replace the
    // clipboard content with the source text of the selection and cancel the default,
    // which would copy the view text; with nothing collapsed they leave the browser's
    // default alone.
    let on_copy = {
        let state = state.clone();
        move |ev: ClipboardEvent| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let (Some(start), Some(end)) = (
                textarea.selection_start().ok().flatten(),
                textarea.selection_end().ok().flatten(),
            ) else {
                return;
            };
            if start == end {
                return; // no selection: a copy must not clear the clipboard
            }
            let doc = {
                let state = state.lock().unwrap();
                fold::selection_text(&state.model, &state.folds, start as usize, end as usize)
            };
            let Some(doc) = doc else { return };
            if let Some(data) = ev.clipboard_data() {
                let _ = data.set_data("text/plain", &doc);
                ev.prevent_default();
            }
        }
    };

    // A cut also removes the selection: the default is cancelled, so the view's selected
    // range is removed here and the input funnel maps the edited view back to the
    // document (the same funnel a keystroke goes through).
    let on_cut = {
        let state = state.clone();
        move |ev: ClipboardEvent| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let (Some(start), Some(end)) = (
                textarea.selection_start().ok().flatten(),
                textarea.selection_end().ok().flatten(),
            ) else {
                return;
            };
            if start == end {
                return;
            }
            let doc = {
                let state = state.lock().unwrap();
                fold::selection_text(&state.model, &state.folds, start as usize, end as usize)
            };
            let Some(data) = ev.clipboard_data() else { return };
            let Some(doc) = doc else {
                // Nothing collapsed: the default cut is already correct.
                return;
            };
            let _ = data.set_data("text/plain", &doc);
            ev.prevent_default();
            let value = textarea.value();
            let next = fold::remove_view_range(&value, start as usize, end as usize);
            let _ = textarea.set_value(&next);
            if let Ok(input) = web_sys::Event::new("input") {
                let _ = textarea.dispatch_event(&input);
            }
        }
    };

    // Mount plus every external change of `value`: the echo of our own `set_value` is
    // skipped (the model already holds it), everything else is pushed into the editor.
    // The first run paints the overlay: the model starts equal to the value, but the
    // DOM nodes only exist after the mount.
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
                if !state.lock().unwrap().painted {
                    controller.render();
                }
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

    // A language switch recomputes the folds (a different language folds differently):
    // everything unfolds, and the textarea value is re-projected from the new view.
    {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            let lang = lang.get();
            let mut state = state.lock().unwrap();
            if lang == state.lang {
                return;
            }
            state.lang = lang.clone();
            state.folds = fold::compute(state.model.text(), &lang);
            let desired =
                fold::project(&state.model, &state.folds).unwrap_or_else(|| state.model.text().to_owned());
            if let Some(textarea) = textarea_ref.get_untracked() {
                if textarea.value() != desired {
                    let _ = textarea.set_value(&desired);
                }
            }
            drop(state);
            controller.render();
        });
    }

    // The fold-button labels follow the UI locale; the buttons are painted by the
    // controller, so the effect repaints the layer after a locale switch.
    {
        let state = state.clone();
        let controller = controller.clone();
        let i18n = i18n.clone();
        Effect::new(move || {
            let _ = i18n.get_locale(); // tracked: re-run on every locale switch
            let labels = (
                t_string!(i18n, code_editor_fold_btn).to_owned(),
                t_string!(i18n, code_editor_unfold_btn).to_owned(),
            );
            let mut state = state.lock().unwrap();
            if state.fold_labels == labels {
                return;
            }
            state.fold_labels = labels;
            drop(state);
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

            <div class="ce-fold-layer" node_ref=fold_layer_ref on:click=on_fold_click></div>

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
                on:copy=on_copy
                on:cut=on_cut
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
