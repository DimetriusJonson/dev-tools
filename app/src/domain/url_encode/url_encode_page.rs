use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::ui_utils::copy_to_clipboard;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::ui::button::{Button, ButtonHeight, ButtonWidth};
use crate::components::ui::icon_button::IconButton;
use crate::components::ui::text_area::TextArea;
use crate::i18n::use_i18n;
use crate::i18n::*;
use urlencoding::{decode, encode};

#[derive(PartialEq, Copy, Clone)]
enum InProgressType {
    None,
    Encode,
    Decode,
}

impl InProgressType {
    fn is_active(self) -> bool {
        self != InProgressType::None
    }
}

#[component]
pub fn UrlEncoderPage() -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Cant get messages context!");

    let (url, set_url) = signal(get_local_store_value("src_url", "".to_owned()));
    let (dst_url, set_dst_url) = signal("".to_owned());
    let (in_progress, set_in_progress) = signal(InProgressType::None);

    let on_encode_click = move |_| {
        spawn_local(async move {
            set_in_progress.set(InProgressType::Encode);
            set_dst_url.set(encode(&url.get_untracked()).to_string());
            set_in_progress.set(InProgressType::None);
        });
    };

    let on_decode_click = move |_| {
        spawn_local(async move {
            set_in_progress.set(InProgressType::Decode);

            match decode(&url.get_untracked()) {
                Ok(decoded_url) => set_dst_url.set(decoded_url.to_string()),
                Err(err) => show_error(err.to_string(), messages),
            }
            set_in_progress.set(InProgressType::None);
        });
    };

    let on_copy_click = move |_| {
        copy_to_clipboard(&dst_url.get());
        show_info(t_string!(i18n, url_page_copied_to_clipboard_msg).to_owned(), messages);
    };

    view! {
        <div class="flex min-h-0 flex-1 flex-col gap-3 px-3 pb-3 pt-3 text-[15px]">
            <TextArea
                name="url".to_owned()
                class_name="h-[27dvh] w-full shrink-0 resize-none md:h-[34dvh]".to_owned()
                placeholder=move || t_string!(i18n, url_page_src_placeholder).to_owned()
                value=url
                set_value=set_url
                on_change=move |_| {
                    set_local_store_value("src_url", &url.read_untracked());
                }
            />

            <div class="flex shrink-0 items-center justify-center gap-4">
                <Button
                    title=move || "".to_owned()
                    label=move || t_string!(i18n, url_page_encode_btn_label).to_owned()
                    button_width=ButtonWidth::Custom
                    button_height=ButtonHeight::Custom
                    class_name="h-12 px-8".to_owned()
                    loading=move || in_progress.get() == InProgressType::Encode
                    on_click=on_encode_click
                    disabled=move || in_progress.get().is_active()
                />
                <Button
                    title=move || "".to_owned()
                    label=move || t_string!(i18n, url_page_decode_btn_label).to_owned()
                    button_width=ButtonWidth::Custom
                    button_height=ButtonHeight::Custom
                    class_name="h-12 px-8".to_owned()
                    loading=move || in_progress.get() == InProgressType::Decode
                    on_click=on_decode_click
                    disabled=move || in_progress.get().is_active()
                />
            </div>

            <section class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
                <div class="flex h-11 shrink-0 items-center justify-end gap-1.5 px-3">
                    <IconButton
                        label=move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned()
                        disabled=move || dst_url.read().is_empty()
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

                <div class="min-h-0 flex-1 overflow-y-auto px-4 py-3 font-mono text-ink">
                    <pre class="whitespace-pre-wrap wrap-break-word break-all"><code>{dst_url}</code></pre>
                </div>
            </section>
        </div>
    }
}
