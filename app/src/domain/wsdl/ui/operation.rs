use json_escape::unescape;
use leptos::html::Div;
use leptos::prelude::*;

use crate::common::json_processor::format_json;
use crate::common::ui_utils::copy_to_clipboard;
use crate::common::xml_processor::{escape_xml, format_xml};
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::layout::property_editor::PropertyEditor;
use crate::components::layout::tabs::{TabItem, Tabs};
use crate::components::ui::button::{
    Button, ButtonColor, ButtonHeight, ButtonTextSize, ButtonWidth,
};
use crate::components::ui::button_world::ButtonWorld;
use crate::components::ui::checkbox_with_label::CheckboxWithLabel;
use crate::components::ui::code_mirror_editor::CodeMirrorEditor;
use crate::components::ui::select_input::SelectInput;
use crate::domain::wsdl::context::WsdlContext;
use crate::domain::wsdl::types::HeaderItem;
use crate::domain::wsdl::util::{
    build_raw_request, build_raw_response, format_raw_response_dump, version_of,
};
use crate::i18n::*;

/// The row above the panels: the names of the operation and the address the call goes to.
#[component]
pub fn WsdlOperationUrlBar(
    #[prop(into)] on_execute: Callback<()>,
    #[prop(into)] on_abort: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let (name, set_name) = signal(String::new());
    let (service_name, set_service_name) = signal(String::new());

    Effect::watch(
        move || wsdl.detail.get(),
        move |detail, _, _| {
            set_name.set(detail.as_ref().map(|detail| detail.name.clone()).unwrap_or_default());
            set_service_name
                .set(detail.as_ref().map(|detail| detail.service_name.clone()).unwrap_or_default());
        },
        false,
    );

    let soap_label = move || {
        let detail = wsdl.detail.get();
        let endpoint_id = wsdl.endpoint_id.get();
        let version = detail
            .as_ref()
            .map(|detail| version_of(&detail.endpoints, &endpoint_id))
            .unwrap_or_else(|| crate::domain::wsdl::SOAP_VERSION_11.to_owned());

        if version == crate::domain::wsdl::SOAP_VERSION_12 {
            "SOAP 1.2".to_owned()
        } else {
            "SOAP 1.1".to_owned()
        }
    };

    view! {
        <div class="flex shrink-0 flex-wrap items-center gap-2 p-2 md:p-4">
            <div class="flex min-w-[96px] max-w-[220px] shrink flex-col justify-center">
                <p class="truncate text-sm font-bold">{move || name.get()}</p>
                <p class="truncate text-[11px] font-semibold opacity-70">
                    {move || format!("{} · {}", service_name.get(), soap_label())}
                </p>
            </div>

            <div class="min-w-0 flex-1">
                <SelectInput
                    name="wsdl-endpoint".to_owned()
                    class_name="w-full".to_owned()
                    label=move || t_string!(i18n, wsdl_endpoint).to_owned()
                    not_selected_text=move || t_string!(i18n, wsdl_no_endpoint).to_owned()
                    options=move || wsdl.detail.get().map(|detail| detail.endpoints.iter()
                        .map(|endpoint| (Some(endpoint.id.clone()), endpoint.url.clone()))
                        .collect()).unwrap_or_default()
                    value=wsdl.endpoint_id.read_only()
                    set_value=wsdl.endpoint_id.write_only()
                    on_change=move |value| wsdl.endpoint_id.set(value)
                />
            </div>

            <Show when=move || wsdl.running.get()
                fallback=move || {
                    let on_execute = on_execute.clone();
                    view! {
                        <ButtonWorld
                            title=move || t_string!(i18n, wsdl_execute).to_owned()
                            loading=move || false
                            disabled=move || wsdl.endpoint_url().is_empty()
                            on_click=move |_| on_execute.run(())
                        />
                    }
                }>
                <Button
                    title=move || t_string!(i18n, wsdl_abort).to_owned()
                    label=move || t_string!(i18n, wsdl_abort).to_owned()
                    color=ButtonColor::Danger
                    button_width=ButtonWidth::Auto
                    button_height=ButtonHeight::Md
                    text_size=ButtonTextSize::Sm
                    loading=move || true
                    disabled=move || false
                    on_click=move |_| on_abort.run(())
                />
            </Show>
        </div>
    }
}

/// A glyph button of the panel toolbars, in the shape the REST client uses for its own
/// `Format`, `Unescape` and `Copy` actions.
fn tool_button(
    label: &'static str,
    title: impl Fn() -> String + Send + Sync + 'static,
    disabled: impl Fn() -> bool + Send + Sync + 'static,
    on_click: Callback<()>,
) -> impl IntoView {
    view! {
        <Button
            label=move || label.to_owned()
            title
            disabled
            loading=move || false
            color=ButtonColor::Custom
            button_width=ButtonWidth::Custom
            button_height=ButtonHeight::Custom
            class_name="text-bold w-8 px-2 text-gray-500 hover:text-green-500".to_owned()
            on_click=move |_| on_click.run(())
        />
    }
}

/// An svg action of a panel toolbar, in the shape the REST client uses for its cURL
/// import: no text, only the glyph, with the blocked state read from the classes.
fn icon_button(
    title: impl Fn() -> String + Send + Sync + 'static,
    disabled: impl Fn() -> bool + Clone + Send + Sync + 'static,
    on_click: Callback<()>,
    glyph: impl IntoView + 'static,
) -> impl IntoView {
    let dimmed = disabled.clone();
    let blocked = disabled.clone();

    view! {
        <div
            class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-gray-500 hover:text-green-500 cursor-pointer"
            class:opacity-40=move || dimmed()
            class:cursor-not-allowed=move || blocked()
            title=title
            on:click=move |_| {
                if !disabled() {
                    on_click.run(());
                }
            }
        >
            {glyph}
        </div>
    }
}

/// The request side: the body fragment, the header rows and the raw dump.
#[component]
pub fn WsdlRequestPanel(
    request_ref: NodeRef<Div>,
    #[prop(into)] on_reset_template: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Failed get messages context");
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let tab_xml_ref = NodeRef::<Div>::new();
    let tab_headers_ref = NodeRef::<Div>::new();
    let tab_raw_ref = NodeRef::<Div>::new();
    let (xml_lang, _) = signal("xml".to_owned());
    let (raw_text, set_raw_text) = signal(String::new());

    let raw_request = Memo::new(move |_| {
        let detail = wsdl.detail.get();
        let endpoint_id = wsdl.endpoint_id.get();
        let url = wsdl.endpoint_url();
        let user_rows = wsdl.user_headers.get().iter().map(|row| row.row()).collect::<Vec<_>>();

        match &detail {
            Some(detail) => build_raw_request(
                &url,
                &version_of(&detail.endpoints, &endpoint_id),
                &detail.soap_action,
                &user_rows,
                &wsdl.xml_body.get(),
            ),
            None => String::new(),
        }
    });

    Effect::watch(
        move || raw_request.get(),
        move |value, _, _| set_raw_text.set(value.clone()),
        false,
    );

    // The dump is always a SOAP envelope, so its markup reads as XML while the request line
    // and the header block above it stay plain content, as the response `Raw` tab does.
    let (raw_lang, set_raw_lang) = signal("text".to_owned());
    Effect::watch(
        move || raw_request.get(),
        move |value, _, _| {
            let lang = if value.contains('<') { "xml" } else { "text" };
            set_raw_lang.set(lang.to_owned());
        },
        false,
    );

    let edited = move || {
        wsdl.detail.get().is_some_and(|detail| detail.input_template != wsdl.xml_body.get())
    };

    let on_format_body =
        Callback::new(move |()| match format_xml(&wsdl.xml_body.get_untracked(), 4) {
            Ok(formatted) => wsdl.xml_body.set(formatted),
            Err(error) => show_error(format!("Cant format xml: {error}"), messages),
        });

    let on_copy_raw = Callback::new(move |()| {
        let text = raw_text.get_untracked();
        if !text.is_empty() {
            copy_to_clipboard(&text);
            show_info(t_string!(i18n, format_page_copied_to_clipboard_msg).to_owned(), messages);
        }
    });

    let on_add_header = Callback::new(move |(name, value): (String, String)| {
        let id = wsdl.user_headers.read_untracked().len().to_string();
        wsdl.user_headers.write().push(HeaderItem::new(&id, &name, &value));
    });

    let on_delete_header = Callback::new(move |id: String| {
        wsdl.user_headers.write().retain(|row| row.id != id);
    });

    let on_change_key = Callback::new(move |(id, name): (String, String)| {
        if let Some(row) = wsdl.user_headers.read_untracked().iter().find(|row| row.id == id) {
            row.name.set(name);
        }
    });

    let on_change_value = Callback::new(move |(id, value): (String, String)| {
        if let Some(row) = wsdl.user_headers.read_untracked().iter().find(|row| row.id == id) {
            row.value.set(value);
        }
    });

    view! {
        <div node_ref=request_ref class="flex flex-col min-h-0 overflow-hidden">
            <Tabs
                tab_selected=wsdl.req_tab.read_only()
                set_tab_selected=wsdl.req_tab.write_only()
                items=move || vec![
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_xml), tab_xml_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_headers), tab_headers_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_raw), tab_raw_ref),
                ]
            />

            <div class="flex-1 min-h-0 overflow-y-auto flex flex-col">
                <div node_ref=tab_xml_ref class="flex flex-col gap-2 w-full">
                    <div class="flex items-center justify-end gap-2">
                        {tool_button(
                            "¶",
                            move || t_string!(i18n, rest_client_req_body_format_title).to_owned(),
                            move || wsdl.xml_body.get().is_empty(),
                            on_format_body.clone(),
                        )}

                        {icon_button(
                            move || t_string!(i18n, wsdl_reset_template).to_owned(),
                            move || !edited(),
                            on_reset_template.clone(),
                            view! {
                                <svg
                                    xmlns="http://www.w3.org/2000/svg"
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                    class="h-4 w-4"
                                >
                                    <polyline points="1 4 1 10 7 10"/>
                                    <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10"/>
                                </svg>
                            },
                        )}
                    </div>

                    <CodeMirrorEditor
                        element_id="wsdl-request-xml".to_owned()
                        class_name="flex-1 min-h-[120px]".to_owned()
                        value=wsdl.xml_body.read_only()
                        set_value=wsdl.xml_body.write_only()
                        lang=xml_lang
                        placeholder=Box::new(move || -> String {
                            t_string!(i18n, wsdl_body_placeholder).to_owned()
                        })
                    />
                </div>

                <div node_ref=tab_headers_ref class="flex flex-col gap-2 w-full">
                    <div class="flex flex-col gap-1">
                        {move || {
                            wsdl.locked_rows()
                                .into_iter()
                                .map(|row| {
                                    view! {
                                        <div
                                            class="flex gap-2 text-sm opacity-60"
                                            title=move || t_string!(i18n, wsdl_locked_header).to_owned()
                                        >
                                            <span class="font-medium">{row.name.clone()}</span>
                                            <span class="truncate">{row.value.clone()}</span>
                                        </div>
                                    }
                                })
                                .collect::<Vec<_>>()
                        }}
                    </div>

                    <PropertyEditor
                        key_label=move || t_string!(i18n, rest_client_header_name).to_owned()
                        value_label=move || t_string!(i18n, rest_client_header_value).to_owned()
                        items=move || wsdl.user_headers.get()
                        on_add=on_add_header
                        on_delete=on_delete_header
                        on_change_key=on_change_key
                        on_change_value=on_change_value
                    />
                </div>

                <div node_ref=tab_raw_ref class="flex flex-col gap-2 w-full">
                    <div class="flex items-center gap-2">
                        {tool_button(
                            "⧉",
                            move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned(),
                            move || raw_text.get().is_empty(),
                            on_copy_raw.clone(),
                        )}
                    </div>

                    <p class="text-weak">{move || t_string!(i18n, vars_raw_hint).to_string()}</p>

                    <CodeMirrorEditor
                        element_id="wsdl-request-raw".to_owned()
                        class_name="min-h-[120px]".to_owned()
                        value=raw_text
                        set_value=set_raw_text
                        lang=raw_lang
                        read_only=true
                    />
                </div>
            </div>
        </div>
    }
}

/// The response side: the answer of the last call, its headers and the raw dump.
#[component]
pub fn WsdlResponsePanel(
    response_ref: NodeRef<Div>,
    #[prop(into)] on_copy: Callback<()>,
    #[prop(into)] on_download: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Failed get messages context");
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let tab_xml_ref = NodeRef::<Div>::new();
    let tab_headers_ref = NodeRef::<Div>::new();
    let tab_raw_ref = NodeRef::<Div>::new();
    let (raw_text, set_raw_text) = signal(String::new());

    let raw_response = Memo::new(move |_| {
        build_raw_response(
            &wsdl.response_status_line.get(),
            &wsdl.response_headers.get(),
            &wsdl.response_body.get(),
        )
    });

    Effect::watch(
        move || raw_response.get(),
        move |value, _, _| set_raw_text.set(value.clone()),
        false,
    );

    // The editable mirror of the received bytes: `Format` and `Unescape` rewrite only what
    // this tab shows, so the stored body and the `Raw` dump keep the exchange as it arrived.
    let (display_body, set_display_body) = signal(String::new());
    Effect::watch(
        move || wsdl.response_body.get(),
        move |body, _, _| set_display_body.set(body.clone()),
        false,
    );

    // A SOAP answer is markup; whatever else the endpoint returned is read as plain text.
    let (res_lang, set_res_lang) = signal("xml".to_owned());
    Effect::watch(
        move || wsdl.response_headers.get(),
        move |headers, _, _| {
            let content_type = headers
                .iter()
                .find(|row| row.name.to_lowercase() == "content-type")
                .map(|row| row.value.to_lowercase())
                .unwrap_or_default();

            let lang = if content_type.contains("json") {
                "json"
            } else if content_type.is_empty() || content_type.contains("xml") {
                "xml"
            } else {
                "text"
            };

            set_res_lang.set(lang.to_owned());
        },
        false,
    );

    let (raw_lang, set_raw_lang) = signal("text".to_owned());
    Effect::watch(
        move || (raw_response.get(), res_lang.get()),
        move |(dump, lang), _, _| {
            let value = if lang == "xml" || dump.contains('<') { "xml" } else { "text" };
            set_raw_lang.set(value.to_owned());
        },
        false,
    );

    let has_response =
        move || !wsdl.response_body.get().is_empty() || wsdl.response_status_code.get() > 0;
    let can_format = move || {
        let lang = res_lang.get();
        (lang == "xml" || lang == "json") && !display_body.get().is_empty()
    };

    let on_format_body = Callback::new(move |()| {
        let text = display_body.get_untracked();

        let formatted: Result<String, String> = match res_lang.get_untracked().as_str() {
            "json" => Ok(format_json(&text, 4)),
            "xml" => format_xml(&text, 4).map_err(|error| error.to_string()),
            _ => Err("unknown response type".to_owned()),
        };

        match formatted {
            Ok(text) => set_display_body.set(text),
            Err(error) => show_error(format!("Cant format response: {error}"), messages),
        }
    });

    let on_unescape_body = Callback::new(move |()| {
        let text = display_body.get_untracked();

        let unescaped: Result<String, String> = match res_lang.get_untracked().as_str() {
            "json" => unescape(&text)
                .decode_utf8()
                .map(|value| value.to_string())
                .map_err(|error| error.to_string()),
            "xml" => escape_xml(&text, false).map_err(|error| error.to_string()),
            _ => Err("unknown response type".to_owned()),
        };

        match unescaped {
            Ok(text) => set_display_body.set(text),
            Err(error) => show_error(format!("Cant unescape response: {error}"), messages),
        }
    });

    let on_copy_raw = Callback::new(move |()| {
        let text = raw_text.get_untracked();
        if !text.is_empty() {
            copy_to_clipboard(&text);
            show_info(t_string!(i18n, format_page_copied_to_clipboard_msg).to_owned(), messages);
        }
    });

    let on_format_raw = Callback::new(move |()| {
        match format_raw_response_dump(
            &wsdl.response_status_line.get_untracked(),
            &wsdl.response_headers.get_untracked(),
            &wsdl.response_body.get_untracked(),
        ) {
            Ok(dump) => set_raw_text.set(dump),
            Err(error) => show_error(format!("Cant format response: {error}"), messages),
        }
    });

    view! {
        <div node_ref=response_ref class="flex flex-col min-h-0 overflow-hidden">
            <Tabs
                tab_selected=wsdl.res_tab.read_only()
                set_tab_selected=wsdl.res_tab.write_only()
                items=move || vec![
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_xml), tab_xml_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_headers), tab_headers_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_raw), tab_raw_ref),
                ]
            />

            <div class="flex-1 min-h-0 overflow-y-auto flex flex-col">
                <div node_ref=tab_xml_ref class="flex flex-col gap-2 w-full">
                    <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                        <span class="opacity-70">
                            {"Status: "}
                            <span class="font-bold">{move || format_status(wsdl.response_status_code.get())}</span>
                        </span>
                        <span class="opacity-70">
                            {"Size: "}
                            <span class="font-bold">{move || format_size(wsdl.response_size.get())}</span>
                        </span>
                        <span class="opacity-70">
                            {"Time: "}
                            <span class="font-bold">{move || format_time(wsdl.response_time.get())}</span>
                        </span>

                        <div class="ml-auto flex items-center gap-2">
                            <Show when=move || has_response()>
                                <CheckboxWithLabel
                                    name="wsdl-save-response".to_owned()
                                    label=move || t_string!(i18n, wsdl_save_response).to_owned()
                                    value=wsdl.save_response
                                />
                            </Show>

                            {tool_button(
                                "¶",
                                move || t_string!(i18n, rest_client_result_format_title).to_owned(),
                                move || !can_format(),
                                on_format_body.clone(),
                            )}

                            {tool_button(
                                "#",
                                move || t_string!(i18n, rest_client_result_unescape_title).to_owned(),
                                move || !can_format(),
                                on_unescape_body.clone(),
                            )}

                            {tool_button(
                                "⧉",
                                move || t_string!(i18n, wsdl_copy_response).to_owned(),
                                move || display_body.get().is_empty(),
                                on_copy.clone(),
                            )}

                            {icon_button(
                                move || t_string!(i18n, wsdl_download).to_owned(),
                                move || !has_response(),
                                on_download.clone(),
                                view! {
                                    <svg
                                        xmlns="http://www.w3.org/2000/svg"
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="2"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                        class="h-4 w-4"
                                    >
                                        <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/>
                                        <polyline points="7 10 12 15 17 10"/>
                                        <line x1="12" y1="15" y2="3"/>
                                    </svg>
                                },
                            )}
                        </div>
                    </div>

                    // The hint and the editor are siblings, not alternatives: the editor is
                    // built once and reads its text on the next change, so mounting it only
                    // when an answer arrives would miss the body of the first call, whatever
                    // its status code.
                    <Show when=move || !has_response()>
                        <p class="text-sm opacity-70">{t_string!(i18n, wsdl_no_response).to_owned()}</p>
                    </Show>

                    <CodeMirrorEditor
                        element_id="wsdl-response-xml".to_owned()
                        class_name="min-h-[120px]".to_owned()
                        value=display_body
                        set_value=set_display_body
                        lang=res_lang
                        read_only=true
                    />
                </div>

                <div node_ref=tab_headers_ref class="flex flex-col gap-1 w-full">
                    {move || {
                        wsdl.response_headers
                            .get()
                            .into_iter()
                            .map(|row| {
                                view! {
                                    <div class="flex gap-2 text-sm">
                                        <span class="font-medium">{row.name.clone()}</span>
                                        <span class="truncate">{row.value.clone()}</span>
                                    </div>
                                }
                            })
                            .collect::<Vec<_>>()
                    }}
                </div>

                <div node_ref=tab_raw_ref class="flex flex-col gap-2 w-full">
                    <div class="flex items-center gap-2">
                        <Show when=move || can_format()>
                            {tool_button(
                                "¶",
                                move || t_string!(i18n, rest_client_result_format_title).to_owned(),
                                move || false,
                                on_format_raw.clone(),
                            )}
                        </Show>

                        {tool_button(
                            "⧉",
                            move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned(),
                            move || raw_text.get().is_empty(),
                            on_copy_raw.clone(),
                        )}
                    </div>

                    <CodeMirrorEditor
                        element_id="wsdl-response-raw".to_owned()
                        class_name="min-h-[120px]".to_owned()
                        value=raw_text
                        set_value=set_raw_text
                        lang=raw_lang
                        read_only=true
                    />
                </div>
            </div>
        </div>
    }
}

fn format_status(status_code: u16) -> String {
    if status_code > 0 { status_code.to_string() } else { "—".to_owned() }
}

fn format_size(size: Option<u64>) -> String {
    match size {
        Some(bytes) => size::Size::from_bytes(bytes).to_string(),
        None => "—".to_owned(),
    }
}

fn format_time(value: u64) -> String {
    if value == 0 {
        return "—".to_owned();
    }

    if value > 1000 { format!("{:.2} s", value as f64 / 1000.0) } else { format!("{value} ms") }
}
