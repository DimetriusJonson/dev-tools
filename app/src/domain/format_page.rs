use std::time::Duration;

use gloo_net::http::Request;
use leptos::html::Div;
use leptos::task::spawn_local;
use leptos::{html, prelude::*};
use leptos_router::hooks::use_navigate;
use leptos_use_fn_debounce_throttle::use_debounce_fn_with_arg;

use crate::common::indexed_local_store::{
    get_prop_value_from_indexed_db, indexed_db_save_prop_value,
};
use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::ui_utils::{copy_to_clipboard, save_file_to_disk};
use crate::components::layout::drag_splitter::DragSplitter;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::ui::button::{Button, ButtonHeight, ButtonLabel, ButtonWidth};
use crate::components::ui::checkbox_with_label::CheckboxWithLabel;
use crate::components::ui::code_editor::{CodeEditor, WrapToggle};
use crate::components::ui::file_input::FileInput;
use crate::components::ui::icon_button::{IconButton, IconButtonColor, IconButtonSize};
use crate::components::ui::select_input::{SelectInput, SelectTextSize};
use crate::domain::share_file::ShareStorage;
use crate::i18n::*;

#[derive(PartialEq, Copy, Clone)]
enum InProgressType {
    None,
    Process,
    Escape,
    FormatFile,
}

impl InProgressType {
    fn is_active(self) -> bool {
        self != InProgressType::None
    }
}

type FormatFuncResult = Result<String, Box<dyn std::error::Error>>;

/// The glyph of the format-file button: braces for JSON, an aligned block for XML.
fn format_icon(lang: &'static str) -> impl IntoView {
    let paths: &[&'static str] = if lang == "json" {
        &[
            "M8 3H7a2 2 0 0 0-2 2v4a2 2 0 0 1-2 2 2 2 0 0 1 2 2v4a2 2 0 0 0 2 2h1",
            "M16 3h1a2 2 0 0 1 2 2v4a2 2 0 0 0 2 2 2 2 0 0 0-2 2v4a2 2 0 0 1-2 2h-1",
        ]
    } else {
        &["M4 6h16", "M4 12h10", "M4 18h13"]
    };

    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
        >
            {paths.iter().map(|d| view! { <path d=*d ></path> }).collect::<Vec<_>>()}
        </svg>
    }
}

#[component]
pub fn FormatPage(
    name: &'static str,
    lang: &'static str,
    mime_type: &'static str,
    format_file_service: &'static str,
    src_placeholder: impl Fn() -> String + Send + Sync + 'static,
    format_func: impl Fn(String, usize) -> FormatFuncResult + 'static + Clone,
    escape_func: impl Fn(String) -> FormatFuncResult + 'static + Clone,
    unescape_func: impl Fn(String) -> FormatFuncResult + 'static + Clone,
) -> impl IntoView {
    let i18n = use_i18n();
    let navigate = use_navigate();

    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let share_storage = use_context::<ShareStorage>().expect("Cant get share storage context!");

    let src_placeholder_memo = Memo::new(move |_| src_placeholder());

    let code_lang = RwSignal::new(lang.to_owned());
    let (src, set_src) = signal("".to_owned());
    let (dst, set_dst) = signal("".to_owned());
    let dst_wrap = RwSignal::new(false);
    let (ident, set_ident) =
        signal(get_local_store_value(&build_store_key(name, "ident"), "4".to_owned()));
    let (in_progress, set_in_progress) = signal(InProgressType::None);
    let formatting = RwSignal::new(
        get_local_store_value(&build_store_key(name, "format"), "true".to_owned())
            .parse::<bool>()
            .unwrap_or_default(),
    );
    let unescaping = RwSignal::new(
        get_local_store_value(&build_store_key(name, "unescape"), "false".to_owned())
            .parse::<bool>()
            .unwrap_or_default(),
    );

    let file_input_ref: NodeRef<html::Input> = NodeRef::new();
    let left_panel_ref = NodeRef::<Div>::new();
    let right_panel_ref = NodeRef::<Div>::new();

    Effect::new(move |_| {
        spawn_local(async move {
            match get_prop_value_from_indexed_db(name, "1", "src").await {
                Ok(src_value) => {
                    if let Some(src_value) = src_value {
                        set_timeout(
                            move || {
                                set_src.set(src_value);
                            },
                            Duration::from_millis(50),
                        );
                    } else {
                        set_timeout(
                            move || {
                                set_src.set("".to_owned());
                            },
                            Duration::from_millis(50),
                        )
                    }
                }
                Err(err) => {
                    set_timeout(
                        move || {
                            set_src.set("".to_owned());
                        },
                        Duration::from_millis(50),
                    );
                    show_error(err.to_string(), messages);
                }
            }
        });
    });

    let save_src_fn = use_debounce_fn_with_arg(
        move |value: String| {
            let name = name.to_owned();
            let value = value.to_owned();
            spawn_local(async move {
                if let Err(err) = indexed_db_save_prop_value(&name, "1", "src", &value).await {
                    show_error(err.to_string(), messages);
                }
            });
        },
        3000.0,
    );

    Effect::watch(
        move || src.get(),
        move |value, _prev, _| {
            save_src_fn(value.to_owned());
        },
        false,
    );

    Effect::watch(
        move || formatting.get(),
        move |value, _prev, _| {
            set_local_store_value(&build_store_key(name, "format"), &value.to_string());
        },
        false,
    );

    Effect::watch(
        move || unescaping.get(),
        move |value, _prev, _| {
            set_local_store_value(&build_store_key(name, "unescape"), &value.to_string());
        },
        false,
    );

    let on_process_click = move |_| {
        let unescape_func = unescape_func.clone();
        let format_func = format_func.clone();
        spawn_local(async move {
            set_in_progress.set(InProgressType::Process);

            let mut result = src.get_untracked();
            if unescaping.get_untracked() {
                match unescape_func(result) {
                    Ok(unescaped_value) => result = unescaped_value,
                    Err(err) => {
                        show_error(err.to_string(), messages);
                        set_in_progress.set(InProgressType::None);
                        return;
                    }
                };
            };

            if formatting.get_untracked() {
                match format_func(result, ident.get_untracked().parse().unwrap_or(4)) {
                    Ok(formatted_value) => result = formatted_value,
                    Err(err) => {
                        show_error(err.to_string(), messages);
                        set_in_progress.set(InProgressType::None);
                        return;
                    }
                };
            }

            set_dst.set(result);

            set_in_progress.set(InProgressType::None);
        });
    };

    let on_format_file_click = move |_| {
        spawn_local(async move {
            set_in_progress.set(InProgressType::FormatFile);

            if let Some(file_input) = file_input_ref.get_untracked()
                && let Some(files) = file_input.files()
                && let Some(file) = files.get(0)
            {
                match Request::post(format_file_service)
                    .header("content-type", mime_type)
                    .body(&file)
                {
                    Ok(request) => match request.send().await {
                        Ok(response) => match response.binary().await {
                            Ok(bytes) => {
                                let file_name = format!("formatted_{}", file.name());
                                match save_file_to_disk(bytes.to_vec(), &file_name, mime_type) {
                                    Ok(_) => show_info(
                                        t_display!(i18n, file_saved_file_msg, file_name)
                                            .to_string(),
                                        messages,
                                    ),
                                    Err(err) => show_error(err, messages),
                                }
                            }
                            Err(err) => show_error(err.to_string(), messages),
                        },
                        Err(err) => show_error(err.to_string(), messages),
                    },
                    Err(err) => show_error(err.to_string(), messages),
                }
            }

            set_in_progress.set(InProgressType::None);
        });
    };

    let on_escape_click = move |_| {
        let escape_func = escape_func.clone();
        spawn_local(async move {
            set_in_progress.set(InProgressType::Escape);

            match escape_func(src.get_untracked()) {
                Ok(unescaped_value) => set_dst.set(unescaped_value),
                Err(err) => show_error(err.to_string(), messages),
            };
            set_in_progress.set(InProgressType::None);
        });
    };

    let on_copy_click = move |_| {
        copy_to_clipboard(&dst.get());
        show_info(t_string!(i18n, format_page_copied_to_clipboard_msg).to_owned(), messages);
    };

    view! {
        <div class="flex min-h-0 flex-1 flex-col gap-3 px-3 pb-3 pt-3 text-[15px] md:flex-row">
            // LEFT SIDE
            <div node_ref=left_panel_ref class="sm:flex-none flex min-h-0 flex-col md:flex-row gap-3 h-[29dvh] md:h-full">
                <section class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
                    <div class="flex h-11 shrink-0 items-center gap-2 px-3">
                        <div class="min-w-0 flex-1">
                            <FileInput node_ref=file_input_ref />
                        </div>
                        <IconButton
                            label=move || {
                                if in_progress.get() == InProgressType::FormatFile {
                                    t_string!(i18n, format_file_progress_label).to_owned()
                                } else {
                                    t_string!(i18n, format_file_btn_label).to_owned()
                                }
                            }
                            color=Signal::derive(move || {
                                if in_progress.get() == InProgressType::FormatFile {
                                    IconButtonColor::Accent
                                } else {
                                    IconButtonColor::Plain
                                }
                            })
                            size=IconButtonSize::Sm
                            disabled=Signal::derive(move || in_progress.get().is_active())
                            on_click=Callback::new(move |_| on_format_file_click(()))
                        >
                            {format_icon(lang)}
                        </IconButton>
                    </div>

                    <div class="min-h-0 flex-1">
                        <CodeEditor
                            element_id=format!("{}-src-code-editor", name)
                            class_name="h-full".to_owned()
                            placeholder=Box::new(move || src_placeholder_memo.get())
                            lang=code_lang.read_only()
                            value=src
                            set_value=set_src
                            read_only=false
                        />
                    </div>
                </section>

                <div class="flex min-h-0 flex-col items-center justify-center gap-4 px-1 md:w-[184px]">
                    <SelectInput
                        name="ident".to_owned()
                        label=move || t_string!(i18n, ident_label).to_owned()
                        text_size=SelectTextSize::Base
                        class_name="w-full".to_owned()
                        not_selected_text=move || "".to_owned()
                        options=move || {vec![
                            (Some("2".to_owned()), t_string!(i18n, ident_option_label_2).to_owned()),
                            (Some("3".to_owned()), t_string!(i18n, ident_option_label_3).to_owned()),
                            (Some("4".to_owned()), t_string!(i18n, ident_option_label_4).to_owned())
                            ]}
                        on_change=move |value: String| {
                            set_local_store_value(&build_store_key(name, "ident"), &value);
                        }
                        value=ident
                        set_value=set_ident
                    />

                    <div class="flex w-full flex-col gap-4">
                        <CheckboxWithLabel
                            name="format".to_owned()
                            value=formatting
                            label=move || t_string!(i18n, formatting_label).to_owned()
                        />

                        <CheckboxWithLabel
                            name="Unescape".to_owned()
                            value=unescaping
                            label=move || t_string!(i18n, unescape_label).to_owned()
                        />
                    </div>

                    <Button
                        title=move || "".to_owned()
                        label=move || "".to_owned()
                        label_type=ButtonLabel::RightArrow
                        button_width=ButtonWidth::Custom
                        button_height=ButtonHeight::Custom
                        class_name="h-10 w-full".to_owned()
                        loading=move || in_progress.get() == InProgressType::Process
                        on_click=on_process_click
                        disabled=move || in_progress.get().is_active()
                    />

                    <Button
                        title=move || "".to_owned()
                        label=move || t_string!(i18n, escape_label).to_owned()
                        button_width=ButtonWidth::Custom
                        button_height=ButtonHeight::Custom
                        class_name="h-10 w-full px-3".to_owned()
                        loading=move || in_progress.get() == InProgressType::Escape
                        on_click=on_escape_click
                        disabled=move || in_progress.get().is_active()
                    />
                </div>
            </div>

            <DragSplitter
                target_ref=left_panel_ref
                second_target_ref=right_panel_ref
                class_name="hidden md:block".to_owned()
                local_store_prop_name=move || format!("{}_left_panel_width", name)
                min_ratio={25.0}
                max_ratio={75.0}
                default_ratio={50.0}/>

            // RIGHT SIDE
            <div node_ref=right_panel_ref class="flex min-h-0 flex-col h-[35dvh] md:h-full">
                <section class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
                    <div class="flex h-11 shrink-0 items-center justify-end gap-1.5 px-3">
                        <WrapToggle wrap=dst_wrap />

                        <IconButton
                            label=move || t_string!(i18n, share_file_btn_label).to_owned()
                            disabled=move || dst.read().is_empty()
                            on_click=Callback::new(move |_| {
                                share_storage.set_text(&dst.read_untracked());
                                navigate(&format!("/share_file?mode={}", name), Default::default());
                            })
                        >
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                            >
                                <circle cx="18" cy="5" r="3"></circle>
                                <circle cx="6" cy="12" r="3"></circle>
                                <circle cx="18" cy="19" r="3"></circle>
                                <line x1="8.59" y1="13.51" x2="15.42" y2="17.49"></line>
                                <line x1="15.41" y1="6.51" x2="8.59" y2="10.49"></line>
                            </svg>
                        </IconButton>

                        <IconButton
                            label=move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned()
                            disabled=move || dst.read().is_empty()
                            on_click=Callback::new(on_copy_click)
                        >
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                            >
                                <rect x="9" y="9" width="12" height="12" rx="2"></rect>
                                <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"></path>
                            </svg>
                        </IconButton>
                    </div>

                    <div class="min-h-0 flex-1">
                        <CodeEditor
                            element_id=format!("{}-code-editor", name)
                            class_name="h-full".to_owned()
                            lang=code_lang.read_only()
                            value=dst
                            set_value=set_dst
                            read_only=true
                            wrap=dst_wrap
                        />
                    </div>
                </section>
            </div>
        </div>
    }
}

fn build_store_key(name: &'static str, key: &'static str) -> String {
    format!("{}_{}", name, key)
}
