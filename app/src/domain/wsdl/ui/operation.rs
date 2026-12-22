use json_escape::unescape;
use leptos::html::Div;
use leptos::prelude::*;

use crate::common::json_processor::format_json;
use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::ui_utils::copy_to_clipboard;
use crate::common::xml_processor::{escape_xml, format_xml};
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::layout::property_editor::PropertyEditor;
use crate::components::layout::tabs::{TabItem, Tabs};
use crate::components::ui::button::{
    Button, ButtonColor, ButtonHeight, ButtonTextSize, ButtonWidth,
};
use crate::components::ui::button_world::ButtonWorld;
use crate::components::ui::code_editor::{CodeEditor, WrapToggle};
use crate::components::ui::icon_button::{IconButton, IconButtonColor};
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
        <div class="flex h-12 shrink-0 flex-wrap items-center gap-2">
            <div class="flex min-w-[96px] max-w-[220px] shrink flex-col justify-center">
                <p class="truncate text-sm font-bold text-ink">{move || name.get()}</p>
                <p class="truncate text-[11px] font-semibold text-ink-muted">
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

/// The glyphs of the panel toolbars, drawn in the shape the REST client uses for the same
/// actions so the two pages read as one product.
#[component]
fn FormatIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" aria-hidden="true"
        >
            <path d="M3 6h18"></path>
            <path d="M3 12h12"></path>
            <path d="M3 18h15"></path>
        </svg>
    }
}

#[component]
fn EraserIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
        >
            <path d="m7 21-4.3-4.3c-1-1-1-2.5 0-3.4l9.6-9.6c1-1 2.5-1 3.4 0l5.6 5.6c1 1 1 2.5 0 3.4L13 21"></path>
            <path d="M22 21H7"></path>
            <path d="m5 11 9 9"></path>
        </svg>
    }
}

#[component]
fn CopyIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
        >
            <rect x="8" y="8" width="14" height="14" rx="2"></rect>
            <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"></path>
        </svg>
    }
}

#[component]
fn DownloadIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
        >
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"></path>
            <polyline points="7 10 12 15 17 10"></polyline>
            <path d="M12 15V3"></path>
        </svg>
    }
}

#[component]
fn ResetIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
        >
            <polyline points="1 4 1 10 7 10"></polyline>
            <path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10"></path>
        </svg>
    }
}

/// An action of a panel toolbar: no text, only the glyph, with the blocked state read
/// from the button's own disabled state.
fn icon_button(
    title: impl Fn() -> String + Send + Sync + 'static,
    disabled: impl Fn() -> bool + Clone + Send + Sync + 'static,
    on_click: Callback<()>,
    glyph: impl IntoView + 'static,
) -> impl IntoView {
    view! {
        <IconButton
            label=title
            color=IconButtonColor::Plain
            disabled=Signal::derive(disabled)
            on_click=Callback::new(move |_| on_click.run(()))
        >
            {glyph}
        </IconButton>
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
    let xml_wrap = RwSignal::new(false);
    let raw_wrap = RwSignal::new(false);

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
        <div node_ref=request_ref class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
            <Tabs
                class_name="shrink-0 border-b border-line px-2 py-1.5".to_owned()
                tab_selected=wsdl.req_tab.read_only()
                set_tab_selected=wsdl.req_tab.write_only()
                items=move || vec![
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_xml), tab_xml_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_headers), tab_headers_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_raw), tab_raw_ref),
                ]
            />

            <div class="flex min-h-0 flex-1 flex-col">
                <div node_ref=tab_xml_ref class="flex min-h-0 flex-1 flex-col w-full">
                    <div class="flex shrink-0 items-center justify-end gap-1 border-b border-line px-2 py-1.5">
                        <WrapToggle wrap=xml_wrap />

                        {icon_button(
                            move || t_string!(i18n, rest_client_req_body_format_title).to_owned(),
                            move || wsdl.xml_body.get().is_empty(),
                            on_format_body.clone(),
                            view! { <FormatIcon/> },
                        )}

                        {icon_button(
                            move || t_string!(i18n, wsdl_reset_template).to_owned(),
                            move || !edited(),
                            on_reset_template.clone(),
                            view! { <ResetIcon/> },
                        )}
                    </div>

                    <div class="min-h-0 flex-1">
                        <CodeEditor
                            element_id="wsdl-request-xml".to_owned()
                            class_name="h-full".to_owned()
                            value=wsdl.xml_body.read_only()
                            set_value=wsdl.xml_body.write_only()
                            lang=xml_lang
                            placeholder=Box::new(move || -> String {
                                t_string!(i18n, wsdl_body_placeholder).to_owned()
                            })
                            wrap=xml_wrap
                        />
                    </div>
                </div>

                <div node_ref=tab_headers_ref class="flex min-h-0 flex-1 flex-col gap-3 p-3 w-full overflow-y-auto">
                    <div class="flex flex-col gap-1">
                        {move || {
                            wsdl.locked_rows()
                                .into_iter()
                                .map(|row| {
                                    view! {
                                        <div
                                            class="flex gap-2 rounded-md bg-surface-alt px-2 py-1 text-[12px] text-ink-muted"
                                            title=move || t_string!(i18n, wsdl_locked_header).to_owned()
                                        >
                                            <span class="font-semibold">{row.name.clone()}</span>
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

                <div node_ref=tab_raw_ref class="flex min-h-0 flex-1 flex-col gap-2 w-full">
                    <div class="flex shrink-0 items-center gap-1 border-b border-line px-2 py-1.5">
                        <WrapToggle wrap=raw_wrap />

                        {icon_button(
                            move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned(),
                            move || raw_text.get().is_empty(),
                            on_copy_raw.clone(),
                            view! { <CopyIcon/> },
                        )}
                    </div>

                    <p class="px-3 text-[12px] text-ink-muted">{move || t_string!(i18n, vars_raw_hint).to_string()}</p>

                    <div class="min-h-0 flex-1 pb-3">
                        <CodeEditor
                            element_id="wsdl-request-raw".to_owned()
                            class_name="h-full".to_owned()
                            value=raw_text
                            set_value=set_raw_text
                            lang=raw_lang
                            read_only=true
                            wrap=raw_wrap
                        />
                    </div>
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
    let xml_wrap = RwSignal::new(false);
    let raw_wrap = RwSignal::new(false);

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

    let format_display = Callback::new(move |()| {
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

    // The `Format` button is a toggle, like the one on the REST client page: while it is on,
    // every new answer is formatted on arrival, not only the one on screen. The header watch
    // above runs first, so the language is already the new answer's by the time this fires.
    // The state is a global preference, kept in local storage like the other editor settings.
    const AUTO_FORMAT_STORE_KEY: &str = "wsdl.autoFormat";
    let auto_format = RwSignal::new(get_local_store_value(AUTO_FORMAT_STORE_KEY, "false".to_owned()) == "true");
    Effect::new(move || {
        set_local_store_value(AUTO_FORMAT_STORE_KEY, &auto_format.get().to_string());
    });
    Effect::watch(
        move || wsdl.response_body.get(),
        move |body, _, _| {
            set_display_body.set(body.clone());
            if auto_format.get_untracked() {
                format_display.run(());
            }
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
        <div node_ref=response_ref class="flex min-h-0 min-w-0 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
            <Tabs
                class_name="shrink-0 border-b border-line px-2 py-1.5".to_owned()
                tab_selected=wsdl.res_tab.read_only()
                set_tab_selected=wsdl.res_tab.write_only()
                items=move || vec![
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_xml), tab_xml_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_headers), tab_headers_ref),
                    TabItem::new_simple(t_string!(i18n, wsdl_tab_raw), tab_raw_ref),
                ]
            />

            <div class="flex min-h-0 flex-1 flex-col">
                <div node_ref=tab_xml_ref class="flex min-h-0 flex-1 flex-col w-full">
                    <div class="flex shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-3 py-1.5">
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {"Status:"}
                            <span class="ml-1 text-[13px] font-bold text-ink">{move || format_status(wsdl.response_status_code.get())}</span>
                        </span>
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {"Size:"}
                            <span class="ml-1 text-[13px] font-bold text-ink">{move || format_size(wsdl.response_size.get())}</span>
                        </span>
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {"Time:"}
                            <span class="ml-1 text-[13px] font-bold text-ink">{move || format_time(wsdl.response_time.get())}</span>
                        </span>

                        <Show when=move || has_response()>
                            <label class="flex cursor-pointer select-none items-center gap-1 text-[12px] font-semibold text-ink">
                                <input type="checkbox" id="wsdl-save-response" class="h-4 w-4 accent-primary"
                                    prop:checked=wsdl.save_response
                                    on:input=move |ev| wsdl.save_response.set(event_target_checked(&ev))
                                />
                                {t_string!(i18n, wsdl_save_response).to_owned()}
                            </label>
                        </Show>

                        <div class="ml-auto flex items-center gap-1">
                            <WrapToggle wrap=xml_wrap />

                            <IconButton
                                label=move || t_string!(i18n, rest_client_result_format_title).to_owned()
                                color=Signal::derive(move || if auto_format.get() {
                                    IconButtonColor::Accent
                                } else {
                                    IconButtonColor::Plain
                                })
                                pressed=Signal::derive(move || auto_format.get())
                                disabled=Signal::derive(move || !can_format())
                                on_click=Callback::new(move |_| {
                                    let next = !auto_format.get_untracked();
                                    auto_format.set(next);
                                    if next {
                                        format_display.run(());
                                    }
                                })
                            >
                                <FormatIcon/>
                            </IconButton>

                            {icon_button(
                                move || t_string!(i18n, rest_client_result_unescape_title).to_owned(),
                                move || !can_format(),
                                on_unescape_body.clone(),
                                view! { <EraserIcon/> },
                            )}

                            {icon_button(
                                move || t_string!(i18n, wsdl_copy_response).to_owned(),
                                move || display_body.get().is_empty(),
                                on_copy.clone(),
                                view! { <CopyIcon/> },
                            )}

                            {icon_button(
                                move || t_string!(i18n, wsdl_download).to_owned(),
                                move || !has_response(),
                                on_download.clone(),
                                view! { <DownloadIcon/> },
                            )}
                        </div>
                    </div>

                    // The hint and the editor are siblings, not alternatives: the editor is
                    // built once and reads its text on the next change, so mounting it only
                    // when an answer arrives would miss the body of the first call, whatever
                    // its status code.
                    <Show when=move || !has_response()>
                        <p class="shrink-0 px-3 py-2 text-[12px] text-ink-muted">
                            {t_string!(i18n, wsdl_no_response).to_owned()}
                        </p>
                    </Show>

                    <div class="min-h-0 flex-1">
                        <CodeEditor
                            element_id="wsdl-response-xml".to_owned()
                            class_name="h-full".to_owned()
                            value=display_body
                            set_value=set_display_body
                            lang=res_lang
                            read_only=true
                            wrap=xml_wrap
                        />
                    </div>
                </div>

                <div node_ref=tab_headers_ref class="flex min-h-0 flex-1 flex-col overflow-y-auto">
                    {move || {
                        wsdl.response_headers
                            .get()
                            .into_iter()
                            .map(|row| {
                                view! {
                                    <div class="flex min-w-0 items-center border-b border-line px-3 py-1.5 text-[13px]">
                                        <span class="w-[40%] min-w-0 truncate font-semibold text-ink">
                                            {row.name.clone()}
                                        </span>
                                        <span class="min-w-0 flex-1 truncate text-ink-muted">
                                            {row.value.clone()}
                                        </span>
                                    </div>
                                }
                            })
                            .collect::<Vec<_>>()
                    }}
                </div>

                <div node_ref=tab_raw_ref class="flex min-h-0 flex-1 flex-col w-full">
                    <div class="flex shrink-0 items-center gap-1 border-b border-line px-2 py-1.5">
                        <WrapToggle wrap=raw_wrap />

                        <Show when=move || can_format()>
                            {icon_button(
                                move || t_string!(i18n, rest_client_result_format_title).to_owned(),
                                move || false,
                                on_format_raw.clone(),
                                view! { <FormatIcon/> },
                            )}
                        </Show>

                        {icon_button(
                            move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned(),
                            move || raw_text.get().is_empty(),
                            on_copy_raw.clone(),
                            view! { <CopyIcon/> },
                        )}
                    </div>

                    <div class="min-h-0 flex-1">
                        <CodeEditor
                            element_id="wsdl-response-raw".to_owned()
                            class_name="h-full".to_owned()
                            value=raw_text
                            set_value=set_raw_text
                            lang=raw_lang
                            read_only=true
                            wrap=raw_wrap
                        />
                    </div>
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
