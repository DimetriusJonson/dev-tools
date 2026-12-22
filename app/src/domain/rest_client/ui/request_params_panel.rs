use crate::common::json_processor::format_json;
use crate::common::ui_utils::safe_updating_ui_value;
use crate::common::xml_processor::format_xml;
use crate::components::layout::drag_splitter::DragSplitter;
use crate::components::layout::message_banner::{Messages, show_error};
use crate::components::layout::tabs::{TabItem, Tabs};
use crate::components::ui::code_editor::{CodeEditor, WrapToggle};
use crate::components::ui::icon_button::{IconButton, IconButtonColor};
use crate::domain::rest_client::model::request_body_kind::RequestBodyKind;
use crate::domain::rest_client::model::request_params::RequestParams;
use crate::domain::rest_client::model::rest_client_context::RestClientContext;
use crate::domain::rest_client::ui::request_body_form_panel::RequestBodyFormPanel;
use crate::domain::rest_client::ui::request_body_multipart_panel::RequestBodyMultipartPanel;
use crate::domain::rest_client::ui::request_cookies_panel::RequestCookiesPanel;
use crate::domain::rest_client::ui::request_headers_panel::RequestHeadersPanel;
use crate::domain::rest_client::ui::request_query_panel::RequestQueryPanel;
use crate::domain::rest_client::util::request_store::build_request_stored_key;
use crate::i18n::*;
use leptos::html::Div;
use leptos::prelude::*;

#[component]
pub fn RequestParamsPanel(
    params: ReadSignal<RequestParams>,
    node_ref: NodeRef<Div>,
) -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");

    let update_lock = RwSignal::new(false);
    let (body_tab_selected, set_body_tab_selected) = signal(0);
    let body_wrap = RwSignal::new(false);

    let tab_body_text_ref = NodeRef::<Div>::new();
    let tab_body_form_encoded_ref = NodeRef::<Div>::new();
    let tab_body_multipart_ref = NodeRef::<Div>::new();
    let params_ref = NodeRef::<Div>::new();
    let body_ref = NodeRef::<Div>::new();

    let (body_lang, set_body_lang) = signal("text".to_owned());
    let tab_headers_ref = NodeRef::<Div>::new();
    let tab_query_ref = NodeRef::<Div>::new();
    let tab_cookies_ref = NodeRef::<Div>::new();

    Effect::watch(
        move || params.read_untracked().body_type().get(),
        move |value, _prev, _| {
            safe_updating_ui_value(update_lock, {
                let body_type = value.clone();
                move || {
                    set_body_tab_selected.set(match body_type {
                        RequestBodyKind::Json => 0,
                        RequestBodyKind::Xml => 1,
                        RequestBodyKind::Text => 2,
                        RequestBodyKind::Formencoded => 3,
                        RequestBodyKind::Multipart => 4,
                    });
                    set_body_lang.set(body_type.to_string());
                }
            });
        },
        false,
    );

    Effect::watch(
        move || body_tab_selected.get(),
        move |value, _prev, _| {
            safe_updating_ui_value(update_lock, {
                let body_tab_selected = *value;
                move || {
                    let body_type = match body_tab_selected {
                        1 => RequestBodyKind::Xml,
                        2 => RequestBodyKind::Text,
                        3 => RequestBodyKind::Formencoded,
                        4 => RequestBodyKind::Multipart,
                        _ => RequestBodyKind::Json,
                    };
                    set_body_lang.set(body_type.to_string());
                    params.read_untracked().set_body_type().set(body_type);
                }
            });
        },
        false,
    );

    // The `Format` button is a toggle, like the one on the result panel: turning it on
    // formats the body, and the accent tint with `aria-pressed` reports the state until
    // it is turned off again.
    let auto_format = RwSignal::new(false);
    let on_format_click = Callback::new(move |_| {
        let next = !auto_format.get_untracked();
        auto_format.set(next);
        if !next {
            return;
        }

        match params.read_untracked().body_type().get_untracked() {
            RequestBodyKind::Json => {
                let formatted =
                    format_json(params.read_untracked().body().read_untracked().as_borrowed(), 4);
                params.read_untracked().set_body().set(formatted);
            }
            RequestBodyKind::Xml => {
                let formatted = match format_xml(
                    params.read_untracked().body().read_untracked().as_borrowed(),
                    4,
                ) {
                    Ok(formatted_xml) => formatted_xml,
                    Err(err) => {
                        show_error(err.to_string(), messages);
                        return;
                    }
                };
                params.read_untracked().set_body().set(formatted);
            }
            RequestBodyKind::Text => (),
            RequestBodyKind::Formencoded => (),
            RequestBodyKind::Multipart => (),
        }
    });

    view! {

        <div node_ref=node_ref class="flex min-h-0 flex-col gap-2">
            <div node_ref=params_ref class="flex min-h-0 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
                <Tabs class_name="shrink-0 border-b border-line px-2 py-1.5".to_owned()
                    tab_selected=params.read_untracked().params_tab_selected() set_tab_selected=params.read_untracked().set_params_tab_selected()
                    items=move || vec![
                        TabItem::new_simple(t_string!(i18n, rest_client_headers_tab), tab_headers_ref),
                        TabItem::new_simple(t_string!(i18n, rest_client_query_tab), tab_query_ref),
                        TabItem::new_simple(t_string!(i18n, rest_client_cookies_tab), tab_cookies_ref),
                    ] />

                <div node_ref=tab_headers_ref class="flex-1 flex flex-col overflow-y-auto p-3">
                    <RequestHeadersPanel params />
                </div>

                <div node_ref=tab_query_ref class="flex-1 flex flex-col overflow-y-auto p-3 gap-4">
                    <RequestQueryPanel params />
                </div>

                <div node_ref=tab_cookies_ref class="flex-1 flex flex-col overflow-y-auto p-3 gap-4">
                    <RequestCookiesPanel params />
                </div>
            </div>

            <DragSplitter
                class_name="hidden md:block".to_owned()
                target_ref=params_ref
                second_target_ref=body_ref
                horizontal=true
                local_store_prop_name=move || build_request_stored_key(rc_context.project.read().as_str(), rc_context.request.read().id(), "headers_height")
                min_ratio={10.0}
                max_ratio={90.0}
                default_ratio={50.0}
                allow_mobile=true
            />

            <div node_ref=body_ref class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
                <div class="shrink-0 border-b border-line px-2 py-1.5">
                    <div class="flex flex-wrap items-center gap-2">
                        <Tabs class_name="".to_owned()
                            tab_selected=body_tab_selected set_tab_selected=set_body_tab_selected
                            items=move || vec![
                                TabItem::new("JSON", RequestBodyKind::Json.content_type(), tab_body_text_ref),
                                TabItem::new("XML", RequestBodyKind::Xml.content_type(), tab_body_text_ref),
                                TabItem::new("Text", RequestBodyKind::Text.content_type(), tab_body_text_ref),
                                TabItem::new("Form-encode", RequestBodyKind::Formencoded.content_type(), tab_body_form_encoded_ref),
                                TabItem::new(t_string!(i18n, rest_client_multipart_tab), RequestBodyKind::Multipart.content_type(), tab_body_multipart_ref),
                            ] />

                        // The wrap and format buttons belong to the markup body tabs only:
                        // the form-encode and multipart panels have no editor of their own.
                        <Show when=move || {
                            matches!(
                                params.read_untracked().body_type().get(),
                                RequestBodyKind::Json | RequestBodyKind::Xml
                            )
                        }>
                            <div class="ml-auto flex shrink-0 items-center gap-1">
                                <WrapToggle wrap=body_wrap />

                                <IconButton
                                    label=move || t_string!(i18n, rest_client_req_body_format_title).to_owned()
                                    color=Signal::derive(move || {
                                        if auto_format.get() {
                                            IconButtonColor::Accent
                                        } else {
                                            IconButtonColor::Plain
                                        }
                                    })
                                    pressed=Signal::derive(move || auto_format.get())
                                    on_click=on_format_click
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" aria-hidden="true"
                                    >
                                        <path d="M3 6h18"></path>
                                        <path d="M3 12h12"></path>
                                        <path d="M3 18h15"></path>
                                    </svg>
                                </IconButton>
                            </div>
                        </Show>
                    </div>
                </div>

                <div id="code_editor" node_ref=tab_body_text_ref class="flex-1">
                    <CodeEditor
                        element_id="request-body-code-editor".to_owned()
                        class_name="h-full".to_owned()
                        lang=body_lang
                        value=params.read_untracked().body()
                        set_value=params.read_untracked().set_body()
                        wrap=body_wrap
                     />
                </div>

                <div node_ref=tab_body_form_encoded_ref class="flex-1 flex flex-col overflow-y-auto p-3 gap-4">
                    <RequestBodyFormPanel params />
                </div>

                <div node_ref=tab_body_multipart_ref class="flex-1 flex flex-col overflow-y-auto p-3 gap-4">
                    <RequestBodyMultipartPanel params />
                </div>
            </div>
        </div>

    }
}
