use crate::components::layout::tabs::{TabItem, Tabs};
use crate::domain::rest_client::model::request_params::RequestParams;
use crate::domain::rest_client::ui::request_body_files_panel::RequestBodyFilesPanel;
use crate::domain::rest_client::ui::request_body_multipart_fields_panel::RequestBodyMultipartFieldsPanel;
use crate::i18n::*;
use leptos::html::Div;
use leptos::prelude::*;

/// The `Form` tab: a `multipart/form-data` body split into plain fields and file parts.
#[component]
pub fn RequestBodyMultipartPanel(params: ReadSignal<RequestParams>) -> impl IntoView {
    let i18n = use_i18n();

    let tab_fields_ref = NodeRef::<Div>::new();
    let tab_files_ref = NodeRef::<Div>::new();

    view! {
        <div class="flex min-h-0 flex-col">
            <Tabs class_name="shrink-0 px-2 pt-2".to_owned()
                tab_selected=params.read_untracked().multipart_tab() set_tab_selected=params.read_untracked().set_multipart_tab()
                items=move || vec![
                    TabItem::new_simple(t_string!(i18n, rest_client_multipart_fields_tab), tab_fields_ref),
                    TabItem::new_simple(t_string!(i18n, rest_client_multipart_files_tab), tab_files_ref),
                ] />

            <div node_ref=tab_fields_ref class="min-h-0 flex-1 p-2">
                <RequestBodyMultipartFieldsPanel params />
            </div>

            <div node_ref=tab_files_ref class="min-h-0 flex-1 p-2">
                <RequestBodyFilesPanel params />
            </div>
        </div>
    }
}
