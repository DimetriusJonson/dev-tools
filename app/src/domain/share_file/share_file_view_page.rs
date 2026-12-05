use std::time::Duration;

use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_query_map;
use model::share_file::share_file_info_dto::ShareFileInfoDto;

use crate::components::layout::message_banner::{Messages, show_error};
use crate::components::ui::button::{Button, ButtonWidth};
use crate::components::ui::button_link::{ButtonLink, ButtonLinkColor, ButtonLinkWidth};
use crate::components::ui::code_mirror_editor::CodeMirrorEditor;
use crate::i18n::*;

#[component]
pub fn ShareFileViewPage() -> impl IntoView {
    let i18n = use_i18n();
    let params = use_query_map();
    let messages = use_context::<Messages>().expect("Cant get messages context!");

    let id = move || params.read().get("id").unwrap_or_default();
    let local =
        move || params.read().get("local").unwrap_or_default().parse::<bool>().unwrap_or_default();

    let share_info_resource = LocalResource::new(move || async move {
        match Request::get("/share_file_info_ex")
            .query([
                ("id", params.read().get("id").unwrap_or_default()),
                ("local", params.read().get("local").unwrap_or("false".to_owned())),
            ])
            .build()
        {
            Ok(request) => match request.send().await {
                Ok(response) => {
                    if response.ok() {
                        match response.json::<ShareFileInfoDto>().await {
                            Ok(dto) => Some(dto),
                            Err(err) => {
                                show_error(format!("Error: {}", err), messages);
                                None
                            }
                        }
                    } else {
                        match response.text().await {
                            Ok(error) => show_error(format!("Error: {}", error), messages),
                            Err(err) => show_error(format!("Error: {}", err), messages),
                        }
                        None
                    }
                }
                Err(err) => {
                    show_error(format!("Error: {}", err), messages);
                    None
                }
            },
            Err(err) => {
                show_error(format!("Error: {}", err), messages);
                None
            }
        }
    });

    let (text, set_text) = signal("".to_owned());
    let (code_lang, set_code_lang) = signal("text".to_owned());

    view! {
        <div class="flex min-h-0 w-full flex-1 flex-col gap-3 px-4 py-4 text-[15px]">
            {move || share_info_resource.get().map(|info| {
                info.map(|info|{
                    let is_image = info.is_image();
                    let file_name = info.file_name().to_owned();
                    let download_file_name = info.file_name().to_owned();
                    let download_srv_name = if local() {"share_local_file_download"} else {"share_file_download"};
                    let dowload_url = format!("/{}?id={}", download_srv_name, id());

                    let dowload_and_remove_url = format!("/{}?id={}&remove=true", download_srv_name, id());

                    let panel_name = file_name.clone();
                    let alt_name = file_name.clone();
                    let size_text = size::Size::from_bytes(info.file_size() as u64).to_string();

                    if info.file_size() < 100 * 1024 && let Some(lang) = get_mime_code_lang(info.mime_type()) {
                        set_code_lang.set(lang.to_owned());
                        load_text(dowload_url.to_owned(), set_text, messages);
                    } else {
                        set_code_lang.set("".to_owned());
                    }

                    view! {
                        <section class="flex items-center justify-center rounded-2xl border border-line bg-surface p-6 shadow-panel"
                            class:hidden=move || !is_image
                        >
                            <img class="max-h-[60dvh] max-w-full object-contain"
                                src={format!("/{}?id={}&thumbnail=true", download_srv_name, id())}
                                alt={alt_name.clone()}/>
                        </section>

                        <section class="flex min-h-0 h-[35dvh] flex-1 flex-col overflow-hidden rounded-2xl border border-line bg-surface shadow-panel md:h-[78dvh]"
                            class:hidden=move || code_lang.read_untracked().is_empty()
                        >
                            <div class="flex h-12 shrink-0 items-center gap-2 px-4 text-xs font-semibold text-ink-muted">
                                <span class="rounded-full bg-secondary px-2.5 py-1 uppercase text-secondary-ink">
                                    {move || code_lang.get()}
                                </span>
                                <span class="truncate">{panel_name.clone()}</span>
                                <span>{"\u{00b7}"}</span>
                                <span>{size_text.clone()}</span>
                            </div>
                            <div class="cm-fill min-h-0 flex-1">
                                <CodeMirrorEditor
                                    element_id="text-code-editor".to_owned()
                                    class_name="h-full".to_owned()
                                    lang=code_lang
                                    value=text
                                    set_value=set_text
                                    read_only=true
                                />
                            </div>
                        </section>

                        <div class="flex flex-wrap items-center justify-center gap-2">
                            <ButtonLink label=move || t_display!(i18n, share_file_view_download_file, file_name = file_name.to_owned()).to_string() href={dowload_url.to_owned()} button_width=ButtonLinkWidth::Auto
                                color=move || ButtonLinkColor::Primary prop:download=download_file_name />

                            <Button
                                title=move || "".to_owned()
                                label=move || t_string!(i18n, share_file_view_download_and_remove_file).to_owned()
                                button_width=ButtonWidth::Auto
                                loading=move || false
                                on_click=move |_| {
                                    if let Err(err) = window().location().set_href(&dowload_and_remove_url) {
                                        show_error(err.as_string().unwrap_or("Failed set href".to_owned()), messages);
                                    }
                                    set_timeout(
                                        move || {
                                            share_info_resource.set(None);
                                        },
                                        Duration::from_secs(1),
                                    );
                                }
                                disabled=move || false
                            />

                        </div>
                    }
                })
            })}
        </div>
    }
}

fn load_text(url: String, set_text: WriteSignal<String>, messages: Messages) {
    spawn_local(async move {
        set_text.set("".to_owned());
        match Request::get(&url).build() {
            Ok(request) => match request.send().await {
                Ok(response) => match response.text().await {
                    Ok(data) => {
                        set_text.set(data);
                    }
                    Err(err) => show_error(err.to_string(), messages),
                },
                Err(err) => show_error(err.to_string(), messages),
            },
            Err(err) => show_error(err.to_string(), messages),
        }
    })
}

fn get_mime_code_lang(mime_type: &str) -> Option<&str> {
    if mime_type == "text/plain" {
        return Some("text");
    }

    if mime_type.contains("json") {
        return Some("json");
    }

    if mime_type.contains("xml") {
        return Some("xml");
    }

    if mime_type.contains("html") {
        return Some("html");
    }

    None
}
