use fast_qr::convert::svg::SvgBuilder;
use fast_qr::convert::{Builder, Shape};
use fast_qr::{ECL, QRBuilder};
use gloo_net::http::Request;
use leptos::html::Div;
use leptos::task::spawn_local;
use leptos::{html, prelude::*};
use leptos_router::hooks::use_query_map;
use model::share_file::{
    share_file_retention::{DEFAULT_RETENTION, normalize_retention},
    share_file_server::ShareFileServerDto,
};
use web_sys::{File, HtmlInputElement};

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::ui_utils::{copy_to_clipboard, is_dev_tools_site};
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::layout::tabs::{TabItem, Tabs};
use crate::components::ui::button::{Button, ButtonWidth};
use crate::components::ui::checkbox_with_label::CheckboxWithLabel;
use crate::components::ui::code_editor::{
    CodeEditor, READ_ONLY_PLAIN_BYTE_THRESHOLD, READ_ONLY_PLAIN_LINE_THRESHOLD,
};
use crate::components::ui::drag_file::DragFile;
use crate::components::ui::file_input::FileInput;
use crate::components::ui::select_input::{SelectInput, SelectTextSize};
use crate::components::ui::text_input::TextInput;
use crate::domain::share_file::ShareStorage;
use crate::i18n::*;

const MAX_FILE_SIZE: usize = 5 * 1024 * 1024;

/// The LocalStorage key of the chosen retention, so the next visit starts with it.
const RETENTION_STORE_KEY: &str = "share_file_retention";

enum UploadResult {
    Success,
    Error(String),
    ExceedSize,
}

/// The extension a content file gets for a format: text reads as a plain `.txt`.
fn content_extension(format: &str) -> &'static str {
    match format {
        "xml" => "xml",
        "text" => "txt",
        _ => "json",
    }
}

#[component]
pub fn ShareFileUploadPage() -> impl IntoView {
    let params = use_query_map();
    let i18n = use_i18n();
    let share_storage = use_context::<ShareStorage>().expect("Cant get share storage context!");

    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let (shared_url, set_shared_url) = signal("".to_owned());
    let (in_progress, set_in_progress) = signal(false);
    let file_input_ref: NodeRef<html::Input> = NodeRef::new();
    let selected_file: RwSignal<Option<File>> = RwSignal::new(None);
    let (custom_server, set_custom_server) = signal("".to_owned());
    let (qr_code_svg, set_qr_code_svg) = signal("".to_owned());
    // The retention picked on the last visit, normalized so a stale or hand-edited
    // LocalStorage value can never ask the server for an unknown lifetime.
    let retention = RwSignal::new(
        normalize_retention(&get_local_store_value(
            RETENTION_STORE_KEY,
            DEFAULT_RETENTION.to_owned(),
        ))
        .to_owned(),
    );
    // Whether the recipient may download the file and remove it in one step. Off by
    // default: only an explicit checkbox on the upload grants the removal, so the
    // "Download and remove" button stays hidden on the view page otherwise.
    let remove_on_download = RwSignal::new(false);

    let upload_success_memo =
        Memo::new(move |_| t_string!(i18n, share_file_upload_success).to_owned());
    let upload_exceed_file_size_memo =
        Memo::new(move |_| t_string!(i18n, share_file_upload_exceed_file_size).to_owned());

    let mode = move || params.read().get("mode").unwrap_or("file".to_owned());

    // The "Content" tab opens when the page was reached with a format from another page, so
    // the text that page handed over lands straight in the editor.
    let initial_format = match mode().as_str() {
        "xml" | "json" | "text" => mode(),
        _ => "json".to_owned(),
    };
    let (tab_selected, set_tab_selected) = signal(usize::from(mode() != "file"));
    let file_tab_ref = NodeRef::<Div>::new();
    let content_tab_ref = NodeRef::<Div>::new();
    let content_name = RwSignal::new(format!("snippet.{}", content_extension(&initial_format)));
    let content_format = RwSignal::new(initial_format);
    let content = RwSignal::new(share_storage.0.get_untracked());

    // The file name follows the format until the user gives it a name of their own.
    Effect::watch(
        move || content_format.get(),
        move |format, _prev, _| {
            let name = content_name.get_untracked();
            if name.is_empty()
                || ["snippet.xml".to_owned(), "snippet.json".to_owned(), "snippet.txt".to_owned()]
                    .iter()
                    .any(|default| *default == name)
            {
                content_name.set(format!("snippet.{}", content_extension(format)));
            }
        },
        false,
    );

    Effect::watch(
        move || shared_url.get(),
        move |value, _prev, _| match QRBuilder::new(value.to_owned()).ecl(ECL::M).build() {
            Ok(qrcode) => {
                set_qr_code_svg.set(SvgBuilder::default().shape(Shape::Square).to_str(&qrcode))
            }
            Err(err) => show_error(err.to_string(), messages),
        },
        false,
    );

    let on_upload_file_click = move |_| {
        if let Some(file) = selected_file.get_untracked() {
            upload_file(
                UploadParams::File(file),
                set_in_progress,
                set_shared_url,
                custom_server.get(),
                retention.get_untracked(),
                remove_on_download.get_untracked(),
                move |upload_result| match upload_result {
                    UploadResult::Success => {
                        selected_file.set(None);
                        if let Some(input_ref) = file_input_ref.write().as_mut() {
                            input_ref.set_files(None);
                        }

                        show_info(upload_success_memo.get_untracked(), messages);
                    }
                    UploadResult::Error(err) => {
                        show_error(err, messages);
                    }
                    UploadResult::ExceedSize => {
                        show_error(upload_exceed_file_size_memo.get_untracked(), messages)
                    }
                },
            );
        }
    };

    let on_upload_content_click = move |_| {
        let name = content_name.get_untracked();
        let format = content_format.get_untracked();
        upload_file(
            UploadParams::Text(
                format.clone(),
                content.get_untracked(),
                if name.trim().is_empty() {
                    format!("snippet.{}", content_extension(&format))
                } else {
                    name
                },
            ),
            set_in_progress,
            set_shared_url,
            custom_server.get(),
            retention.get_untracked(),
            remove_on_download.get_untracked(),
            move |upload_result| match upload_result {
                UploadResult::Success => {
                    show_info(upload_success_memo.get_untracked(), messages);
                }
                UploadResult::Error(err) => {
                    show_error(err, messages);
                }
                UploadResult::ExceedSize => {
                    show_error(upload_exceed_file_size_memo.get_untracked(), messages)
                }
            },
        );
    };

    let on_copy_click = move |_| {
        copy_to_clipboard(&shared_url.get());
        show_info(
            t_string!(i18n, share_file_upload_page_copied_to_clipboard_msg).to_owned(),
            messages,
        );
    };

    let custom_servers_resource = LocalResource::new(async move || {
        match Request::get("/share_file_custom_servers").build() {
            Ok(request) => match request.send().await {
                Ok(response) => match response.json::<Vec<ShareFileServerDto>>().await {
                    Ok(servers) => {
                        let mut result = Vec::new();
                        for server in servers {
                            result.push((
                                Some(server.url().to_owned()),
                                server.description().to_owned(),
                            ));
                        }
                        result
                    }
                    Err(_err) => Vec::new(),
                },
                Err(_err) => Vec::new(),
            },
            Err(_err) => Vec::new(),
        }
    });

    view! {
        <div class="flex min-h-0 w-full flex-1 flex-col px-4 py-5 text-[15px]">
            <div class="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col gap-4">
                <div class="flex shrink-0 items-center justify-between gap-3">
                    <Tabs
                        class_name="min-w-0".to_owned()
                        items=move || {
                            vec![
                                TabItem::new_simple(
                                    &t_string!(i18n, share_file_tab_file).to_owned(),
                                    file_tab_ref,
                                ),
                                TabItem::new_simple(
                                    &t_string!(i18n, share_file_tab_content).to_owned(),
                                    content_tab_ref,
                                ),
                            ]
                        }
                        tab_selected=tab_selected
                        set_tab_selected=set_tab_selected
                    />

                    <div class="flex items-center gap-3"
                        class:hidden=move || !shared_url.get().is_empty()>
                        <CheckboxWithLabel
                            name="remove_on_download".to_owned()
                            value=remove_on_download
                            label=move || t_string!(i18n, share_file_remove_on_download_label).to_owned()
                        />
                        <div class="w-44 shrink-0">
                            <SelectInput
                                name={"retention".to_owned()}
                                class_name="w-full".to_owned()
                                text_size=SelectTextSize::Base
                                value=retention.read_only()
                                set_value=retention.write_only()
                                label=move || t_string!(i18n, share_file_retention_label).to_owned()
                                not_selected_text=move || "".to_owned()
                                options=move || {
                                    let mut options = vec![
                                        (Some("1d".to_owned()), t_string!(i18n, share_file_retention_1d).to_owned()),
                                        (Some("3d".to_owned()), t_string!(i18n, share_file_retention_3d).to_owned()),
                                        (Some("7d".to_owned()), t_string!(i18n, share_file_retention_7d).to_owned()),
                                    ];
                                    // "Don't store" and "Always" only make sense on a self-hosted
                                    // instance; the public dev-tools site keeps the plain day options.
                                    if !is_dev_tools_site() {
                                        options.push((Some("none".to_owned()), t_string!(i18n, share_file_retention_none).to_owned()));
                                        options.push((Some("always".to_owned()), t_string!(i18n, share_file_retention_always).to_owned()));
                                    }
                                    options
                                }
                                on_change=move |value: String| {
                                    let normalized = normalize_retention(&value).to_owned();
                                    set_local_store_value(RETENTION_STORE_KEY, &normalized);
                                }
                            />
                        </div>
                    </div>
                </div>

                <div node_ref=file_tab_ref class="hidden">
                    <div class="flex flex-col gap-4">
                        <section class="fade-in flex justify-center rounded-2xl border border-line bg-surface p-5 shadow-panel"
                            class:hidden=move || !shared_url.get().is_empty()>
                            <DragFile
                                on_drop_file=move |file| {
                                    upload_file(UploadParams::File(file), set_in_progress, set_shared_url, custom_server.get(), retention.get_untracked(), remove_on_download.get_untracked(), move |upload_result| {
                                        match upload_result {
                                            UploadResult::Success => {
                                                selected_file.set(None);
                                                if let Some(input_ref) = file_input_ref.write().as_mut() {
                                                    input_ref.set_files(None);
                                                }
                                                show_info(upload_success_memo.get_untracked(), messages);
                                            },
                                            UploadResult::Error(err) => {
                                                show_error(err, messages);
                                            },
                                            UploadResult::ExceedSize => {
                                                show_error(upload_exceed_file_size_memo.get_untracked(), messages)
                                            },
                                        }
                                    });
                                }
                                on_paste_file=move |file| {selected_file.set(Some(file));}
                                on_click=Callback::new(move |_| {
                                    // Reuse the page's own file input so a picked file lands in the
                                    // same change handler as the button below the drop zone.
                                    if let Some(input) = file_input_ref.get_untracked() {
                                        let _ = input.click();
                                    }
                                })
                                />
                        </section>

                        <section class="flex flex-wrap items-center gap-3 rounded-2xl border border-line bg-surface p-5 shadow-panel"
                            class:hidden=move || !shared_url.get().is_empty()>
                            <div class="min-w-0 flex-1">
                                <FileInput node_ref=file_input_ref on:change=move |event| {
                                    let input_file = event_target::<HtmlInputElement>(&event);
                                    if let Some(files) = input_file.files() && files.length() > 0 {
                                        selected_file.set(files.get(0));
                                    }
                                }/>
                            </div>
                            <Button
                                title=move || "".to_owned()
                                label=move || t_string!(i18n, share_file_upload_page_upload_btn_label).to_owned()
                                button_width=ButtonWidth::Auto
                                loading=move || in_progress.get()
                                on_click=on_upload_file_click
                                disabled=move || in_progress.get() || selected_file.read().is_none()
                            />
                        </section>
                    </div>
                </div>

                <div node_ref=content_tab_ref class="hidden min-h-0 flex-1">
                    <section class="flex h-full min-h-0 flex-col gap-4 rounded-2xl border border-line bg-surface p-5 shadow-panel"
                        class:hidden=move || !shared_url.get().is_empty()>
                        <h2 class="shrink-0 text-[15px] font-bold text-ink">
                            {t!(i18n, share_file_tab_content)}
                        </h2>

                        <div class="flex shrink-0 flex-wrap items-end gap-3">
                            <label class="flex min-w-0 flex-1 flex-col gap-1 text-[13px] font-bold text-ink-muted">
                                {t!(i18n, share_file_content_filename_label)}
                                <TextInput
                                    name={"content_name".to_owned()}
                                    class_name="w-full".to_owned()
                                    placeholder=move || "".to_owned()
                                    input_type={"text".to_owned()}
                                    value=content_name.read_only()
                                    set_value=content_name.write_only()
                                />
                            </label>

                            <div class="w-40">
                                <SelectInput
                                    name={"content_format".to_owned()}
                                    class_name="w-full".to_owned()
                                    text_size=SelectTextSize::Base
                                    value=content_format.read_only()
                                    set_value=content_format.write_only()
                                    label=move || t_string!(i18n, share_file_content_format_label).to_owned()
                                    not_selected_text=move || "".to_owned()
                                    options=move || {vec![
                                        (Some("xml".to_owned()), "XML".to_owned()),
                                        (Some("json".to_owned()), "JSON".to_owned()),
                                        (Some("text".to_owned()), "TXT".to_owned()),
                                        ]}
                                    on_change=move |_value: String| {}
                                />
                            </div>
                        </div>

                        <div class="min-h-40 flex-1 overflow-hidden rounded-lg border border-line bg-surface">
                            <CodeEditor
                                element_id="share-file-content-editor".to_owned()
                                class_name="h-full".to_owned()
                                placeholder=Box::new(
                                    move || t_string!(i18n, share_file_content_placeholder).to_owned(),
                                )
                                lang=content_format.read_only()
                                value=content.read_only()
                                set_value=content.write_only()
                                read_only=false
                                // The content arrives from the format page's read-only
                                // editor, and the overlay paint is windowed, so keep the
                                // highlighting up to the hard limit instead of degrading
                                // to a plain textarea past 20k lines / 1 MB.
                                plain_limit=(
                                    READ_ONLY_PLAIN_LINE_THRESHOLD,
                                    READ_ONLY_PLAIN_BYTE_THRESHOLD,
                                )
                                init_on_mount=true
                            />
                        </div>

                        <div class="flex shrink-0 justify-end gap-2">
                            <Button
                                title=move || "".to_owned()
                                label=move || t_string!(i18n, share_file_upload_page_upload_btn_label).to_owned()
                                button_width=ButtonWidth::Auto
                                loading=move || in_progress.get()
                                on_click=on_upload_content_click
                                disabled=move || in_progress.get() || content.read().trim().is_empty()
                            />
                        </div>
                    </section>
                </div>

                {move || custom_servers_resource.get().map(|custom_servers| {
                        let hidden = custom_servers.is_empty() || !shared_url.get().is_empty();
                        view! {
                            <section class="flex shrink-0 flex-wrap items-center gap-2 rounded-2xl border border-line bg-surface p-5 shadow-panel"
                                class:hidden=hidden>
                                <label for="server_addr" class="text-[13px] font-bold text-ink-muted"
                                    title=move || {t_string!(i18n, share_file_upload_page_server_addr_title).to_owned()}
                                >
                                    {t!(i18n, share_file_upload_page_server_addr_label)}
                                </label>
                                <SelectInput
                                    class_name="min-w-0 flex-1".to_owned()
                                    name={"server_addr".to_owned()}
                                    value={custom_server}
                                    set_value={set_custom_server}
                                    label=move || "Server addr".to_owned()
                                    title=Box::new(move || t_string!(i18n, share_file_upload_page_server_addr_descr).to_owned())
                                    options=move || custom_servers.clone()
                                    not_selected_text={move || t_string!(i18n, share_file_upload_page_server_addr_not_selected).to_owned()}
                                    on_change=move |_| {}
                                />
                            </section>
                        }.into_view()
                    }
                )}

                <Show when=move || { !shared_url.get().is_empty() }>
                    <section class="fade-in flex flex-col gap-4 rounded-2xl border border-line bg-surface p-5 shadow-panel">
                        <div class="flex min-w-0 items-center gap-2">
                            <span class="shrink-0 text-[13px] font-bold text-ink-muted">
                                {t!(i18n, share_file_upload_link_label)}
                            </span>
                            <span class="min-w-0 flex-1 truncate text-[13px] font-semibold text-link">
                                {shared_url.get()}
                            </span>
                        </div>

                        <Button
                            title=move || "".to_owned()
                            label=move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned()
                            button_width=ButtonWidth::Auto
                            loading=move || in_progress.get()
                            on_click=on_copy_click
                            disabled=move || in_progress.get()
                        />

                        <div class="flex w-full justify-center px-4" inner_html=qr_code_svg />
                    </section>
                </Show>
            </div>
        </div>
    }
}

fn upload_file(
    params: UploadParams,
    set_in_progress: WriteSignal<bool>,
    set_shared_url: WriteSignal<String>,
    custom_server_url: String,
    retention: String,
    remove_on_download: bool,
    callback: impl Fn(UploadResult) + Send + Sync + 'static,
) {
    spawn_local(async move {
        set_in_progress.set(true);

        let mut result = UploadResult::Success;

        let (service_name, max_file_size) = if !custom_server_url.is_empty() {
            ("/share_local_file_upload", usize::MAX)
        } else {
            ("/share_file_upload", MAX_FILE_SIZE)
        };

        let request = match params {
            UploadParams::File(file) => {
                if file.size() <= max_file_size as f64 {
                    Request::post(service_name)
                        .header("content-type", &file.type_())
                        .query([
                            ("file_name", file.name()),
                            ("retention", retention.clone()),
                            ("remove_on_download", remove_on_download.to_string()),
                        ])
                        .body(&file)
                } else {
                    set_in_progress.set(false);
                    callback(UploadResult::ExceedSize);
                    return;
                }
            }
            UploadParams::Text(media_type, text, file_name) => {
                if text.len() <= max_file_size {
                    Request::post(service_name)
                        .header("content-type", get_media_content_type(&media_type))
                        .query([
                            ("file_name", file_name),
                            ("retention", retention.clone()),
                            ("remove_on_download", remove_on_download.to_string()),
                        ])
                        .body(&text)
                } else {
                    set_in_progress.set(false);
                    callback(UploadResult::ExceedSize);
                    return;
                }
            }
        };

        match request {
            Ok(request) => match request.send().await {
                Ok(response) => {
                    if response.status() == 200 {
                        let server_url =
                            response.headers().get("remote-server-url").unwrap_or_else(|| {
                                if let Some(window) = web_sys::window() {
                                    let location = window.location();
                                    return location.origin().to_owned().unwrap_or_default();
                                }
                                "".to_owned()
                            });

                        let mut file_url = None;
                        if !custom_server_url.is_empty() {
                            match response.text().await {
                                Ok(resp_text) => {
                                    file_url = Some(format!(
                                        "{}/share_file/view?id={}&local=true",
                                        custom_server_url, resp_text
                                    ))
                                }
                                Err(err) => result = UploadResult::Error(err.to_string()),
                            }
                        } else {
                            match response.text().await {
                                Ok(resp_text) => {
                                    file_url = Some(format!(
                                        "{}/share_file/view?id={}",
                                        server_url, resp_text
                                    ))
                                }
                                Err(err) => result = UploadResult::Error(err.to_string()),
                            }
                        }

                        if let Some(file_url) = file_url {
                            set_shared_url.set(file_url.to_owned());
                        }
                    } else {
                        result = UploadResult::Error(response.status_text());
                    }
                }
                Err(err) => result = UploadResult::Error(err.to_string()),
            },
            Err(err) => result = UploadResult::Error(err.to_string()),
        }

        set_in_progress.set(false);
        callback(result);
    });
}

fn get_media_content_type(media_type: &str) -> &str {
    match media_type {
        "xml" => "application/xml",
        "json" => "application/json",
        _ => "text/plain",
    }
}

enum UploadParams {
    File(File),
    Text(String, String, String),
}
