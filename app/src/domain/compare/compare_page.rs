use crate::common::indexed_local_store::{
    get_prop_value_from_indexed_db, indexed_db_save_prop_value,
};
use crate::common::text_diff::{DiffHighlight, diff_texts};
use crate::components::layout::message_banner::{Messages, show_error};
use crate::components::ui::button::{Button, ButtonHeight, ButtonWidth};
use crate::components::ui::code_mirror_editor::{CodeMirrorEditor, EditorHighlight};
use crate::components::ui::icon_button::{IconButton, IconButtonColor, IconButtonSize};
use crate::i18n::*;
use leptos::ev::MouseEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_use_fn_debounce_throttle::use_debounce_fn_with_arg;

const STORE_NAME: &str = "compare";
const STORE_ID: &str = "1";
const LEFT_PROP: &str = "text1";
const RIGHT_PROP: &str = "text2";

const ADDED_LINE_CLASS: &str = "cm-diff-line-added";
const ADDED_MARK_CLASS: &str = "cm-diff-mark-added";
const REMOVED_LINE_CLASS: &str = "cm-diff-line-removed";
const REMOVED_MARK_CLASS: &str = "cm-diff-mark-removed";

#[component]
pub fn ComparePage() -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Cant get messages context!");

    let (left_text, set_left_text) = signal("".to_owned());
    let (right_text, set_right_text) = signal("".to_owned());
    let (left_marks, set_left_marks) = signal(Vec::new());
    let (right_marks, set_right_marks) = signal(Vec::new());
    let (summary, set_summary) = signal("".to_owned());

    // The language is read from the text, so a pasted XML or JSON document is coloured
    // without asking the user for it.
    let left_lang = RwSignal::new(detect_language(&left_text.get_untracked()));
    let right_lang = RwSignal::new(detect_language(&right_text.get_untracked()));

    // Nothing is written back until the stored texts have arrived, otherwise the first
    // render of an empty field would erase what the last session left.
    let hydrated = RwSignal::new(false);

    Effect::new(move |_| {
        spawn_local(async move {
            let left = get_prop_value_from_indexed_db(STORE_NAME, STORE_ID, LEFT_PROP).await;
            let right = get_prop_value_from_indexed_db(STORE_NAME, STORE_ID, RIGHT_PROP).await;

            match left {
                Ok(Some(value)) => set_left_text.set(value),
                Ok(None) => {}
                Err(err) => show_error(err.to_string(), messages),
            }

            match right {
                Ok(Some(value)) => set_right_text.set(value),
                Ok(None) => {}
                Err(err) => show_error(err.to_string(), messages),
            }

            hydrated.set(true);
        });
    });

    let save_left = use_debounce_fn_with_arg(
        move |value: String| {
            spawn_local(async move {
                if let Err(err) =
                    indexed_db_save_prop_value(STORE_NAME, STORE_ID, LEFT_PROP, &value).await
                {
                    show_error(err.to_string(), messages);
                }
            });
        },
        3000.0,
    );

    let save_right = use_debounce_fn_with_arg(
        move |value: String| {
            spawn_local(async move {
                if let Err(err) =
                    indexed_db_save_prop_value(STORE_NAME, STORE_ID, RIGHT_PROP, &value).await
                {
                    show_error(err.to_string(), messages);
                }
            });
        },
        3000.0,
    );

    // An edit invalidates the marks: they belong to the text they were computed from.
    Effect::watch(
        move || left_text.get(),
        move |text, _prev, _| {
            set_language(left_lang, detect_language(text));
            set_left_marks.set(Vec::new());
            set_summary.set("".to_owned());

            if hydrated.get_untracked() {
                save_left(text.to_owned());
            }
        },
        false,
    );

    Effect::watch(
        move || right_text.get(),
        move |text, _prev, _| {
            set_language(right_lang, detect_language(text));
            set_right_marks.set(Vec::new());
            set_summary.set("".to_owned());

            if hydrated.get_untracked() {
                save_right(text.to_owned());
            }
        },
        false,
    );

    let on_compare_click = move |_| {
        let result = diff_texts(&left_text.get_untracked(), &right_text.get_untracked());

        set_left_marks.set(editor_marks(&result.left, REMOVED_LINE_CLASS, REMOVED_MARK_CLASS));
        set_right_marks.set(editor_marks(&result.right, ADDED_LINE_CLASS, ADDED_MARK_CLASS));

        set_summary.set(if result.identical {
            t_string!(i18n, compare_page_identical_msg).to_string()
        } else {
            t_display!(
                i18n,
                compare_page_summary_msg,
                added = result.stats.added,
                removed = result.stats.removed,
                changed = result.stats.changed
            )
            .to_string()
        });
    };

    let on_swap_click = Callback::new(move |_: MouseEvent| {
        let left = left_text.get_untracked();
        set_left_text.set(right_text.get_untracked());
        set_right_text.set(left);

        set_left_marks.set(Vec::new());
        set_right_marks.set(Vec::new());
        set_summary.set("".to_owned());
    });

    view! {
        <div class="flex-1 flex flex-col md:grid md:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] md:grid-rows-[minmax(0,1fr)] gap-3 px-3 pb-3 pt-3 text-[15px]">
            <section class="cm-fill h-[40dvh] md:h-full min-h-0 overflow-hidden rounded-lg border border-line bg-surface shadow-panel"
                aria-label=move || t_string!(i18n, compare_page_source_tab).to_string()
            >
                <CodeMirrorEditor
                    element_id="compare-left-code-editor".to_owned()
                    class_name="h-full".to_owned()
                    placeholder=Box::new(move || t_display!(i18n, compare_page_text1_placeholder).to_string())
                    lang=left_lang.read_only()
                    value=left_text
                    set_value=set_left_text
                    read_only=false
                    init_on_mount=true
                    highlights=left_marks
                />
            </section>

            <div class="flex flex-row md:flex-col gap-3 items-center justify-center">
                <Button
                    title=move || "".to_owned()
                    label=move || t_display!(i18n, compare_btn_label).to_string()
                    button_width=ButtonWidth::Custom
                    button_height=ButtonHeight::Custom
                    class_name="h-12 w-full px-4".to_owned()
                    loading=move || false
                    on_click=on_compare_click
                    disabled=move || false
                />

                <IconButton
                    label=move || t_string!(i18n, compare_page_swap_label).to_string()
                    size=IconButtonSize::Lg
                    color=IconButtonColor::Accent
                    on_click=on_swap_click
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"
                        stroke-linecap="round" stroke-linejoin="round"
                    >
                        <path d="M7 16V4"></path>
                        <path d="m3 8 4-4 4 4"></path>
                        <path d="M17 8v12"></path>
                        <path d="m13 16 4 4 4-4"></path>
                    </svg>
                </IconButton>

                <Show when=move || !summary.read().is_empty()>
                    <p class="fade-in max-w-[10rem] text-center text-xs font-semibold leading-relaxed text-ink-muted">
                        {summary}
                    </p>
                </Show>
            </div>

            <section class="cm-fill h-[40dvh] md:h-full min-h-0 overflow-hidden rounded-lg border border-line bg-surface shadow-panel"
                aria-label=move || t_string!(i18n, compare_page_result_tab).to_string()
            >
                <CodeMirrorEditor
                    element_id="compare-right-code-editor".to_owned()
                    class_name="h-full".to_owned()
                    placeholder=Box::new(move || t_display!(i18n, compare_page_text2_placeholder).to_string())
                    lang=right_lang.read_only()
                    value=right_text
                    set_value=set_right_text
                    read_only=false
                    init_on_mount=true
                    highlights=right_marks
                />
            </section>
        </div>
    }
}

/// Reconfiguring an editor rebuilds it, so the language is written only when it really
/// changed: a keystroke inside text of the same kind must not touch the editor.
fn set_language(signal: RwSignal<String>, language: String) {
    if signal.get_untracked() != language {
        signal.set(language);
    }
}

fn detect_language(text: &str) -> String {
    let trimmed = text.trim_start();

    if trimmed.starts_with('<') {
        "xml".to_owned()
    } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
        "json".to_owned()
    } else {
        "text".to_owned()
    }
}

fn editor_marks(
    highlights: &[DiffHighlight],
    line_class: &'static str,
    mark_class: &'static str,
) -> Vec<EditorHighlight> {
    highlights
        .iter()
        .map(|highlight| EditorHighlight {
            from: highlight.from,
            to: highlight.to,
            line: highlight.line,
            class: if highlight.line { line_class } else { mark_class },
        })
        .collect()
}
