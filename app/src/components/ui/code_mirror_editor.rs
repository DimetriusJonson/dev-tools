use crate::{
    code_mirror::{
        code_editor_change_lang, init_code_editor, set_code_editor_highlights,
        set_code_editor_value,
    },
    common::ui_utils::safe_updating_ui_value,
};
use leptos::html::Div;
use leptos::prelude::*;
use serde::Serialize;
use web_sys::wasm_bindgen::{JsValue, prelude::Closure};

/// A range of the document to paint, with positions in UTF-16 code units, which is what
/// CodeMirror counts. `line` paints the whole line background, otherwise a mark inside it.
#[derive(Clone, PartialEq, Serialize)]
pub struct EditorHighlight {
    pub from: usize,
    pub to: usize,
    pub line: bool,
    pub class: &'static str,
}

#[component]
pub fn CodeMirrorEditor(
    element_id: String,
    #[prop(optional)] class_name: String,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    lang: ReadSignal<String>,
    #[prop(optional)] hidden: Option<Box<dyn Fn() -> bool + Send + Sync + 'static>>,
    #[prop(optional)] read_only: bool,
    #[prop(optional)] placeholder: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
    /// Marks drawn over the document, e.g. the changed lines of a diff. Editing the text
    /// clears them, because a decoration is only meaningful for the text it was built from.
    #[prop(optional)]
    highlights: Option<ReadSignal<Vec<EditorHighlight>>>,
    /// Creates the editor while the component mounts instead of waiting for the first
    /// change of `value`. Needed where the field may stay empty, otherwise there would be
    /// nothing to type into.
    #[prop(optional)]
    init_on_mount: bool,
) -> impl IntoView {
    let update_lock = RwSignal::new(false);
    let (editor_view, set_editor_view) = signal(JsValue::null());
    let container_ref = NodeRef::<Div>::new();

    let placeholder_memo = Memo::new(move |_| match &placeholder {
        Some(placeholder) => placeholder(),
        None => "".to_owned(),
    });

    Effect::watch(
        move || (value.get(), container_ref.get().is_some()),
        move |_value, _prev, _initial| {
            let Some(element) = container_ref.get_untracked() else {
                return;
            };

            if editor_view.read_untracked().is_null() {
                let on_change = Closure::wrap(Box::new(move |new_val: String| {
                    safe_updating_ui_value(update_lock, move || set_value.set(new_val.to_owned()));
                }) as Box<dyn FnMut(String)>);

                set_editor_view.set(init_code_editor(
                    element.as_ref(),
                    &value.read_untracked(),
                    &lang.read_untracked(),
                    read_only,
                    &placeholder_memo.get_untracked(),
                    on_change.as_ref(),
                ));

                on_change.forget();

                // The document is already created with the current text, so there is
                // nothing to push into it.
                return;
            }

            safe_updating_ui_value(update_lock, move || {
                set_code_editor_value(&editor_view.read_untracked(), &value.read_untracked());
            });
        },
        // An empty field never changes `value`, so an editor meant to exist from the start
        // has to be created here instead of waiting for a change that may never come.
        init_on_mount,
    );

    Effect::watch(
        move || lang.get(),
        move |lang, _prev, _| {
            if !editor_view.read_untracked().is_null() {
                let on_change = Closure::wrap(Box::new(move |new_val: String| {
                    safe_updating_ui_value(update_lock, move || set_value.set(new_val.to_owned()));
                }) as Box<dyn FnMut(String)>);

                code_editor_change_lang(
                    &editor_view.read_untracked(),
                    lang,
                    read_only,
                    &placeholder_memo.get_untracked(),
                    on_change.as_ref(),
                );

                on_change.forget();
            }
        },
        false,
    );

    if let Some(highlights) = highlights {
        Effect::watch(
            move || highlights.get(),
            move |highlights, _prev, _| {
                let editor = editor_view.read_untracked();
                if editor.is_null() {
                    return;
                }

                let json = serde_json::to_string(highlights).unwrap_or_else(|_| "[]".to_owned());
                set_code_editor_highlights(&editor, &json);
            },
            false,
        );
    }

    view! {
        <div id={element_id.to_owned()} node_ref=container_ref
            class={format!("w-full bg-surface {}", class_name)}
            class:hidden={ move || hidden.as_ref().map(|v| v()).unwrap_or_default()}
        >
        </div>
    }
}
