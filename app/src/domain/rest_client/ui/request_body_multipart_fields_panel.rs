use crate::components::layout::property_editor::PropertyEditor;
use crate::domain::rest_client::model::request_body_multipart::RequestBodyMultipartValue;
use crate::domain::rest_client::model::request_params::RequestParams;
use crate::i18n::*;
use leptos::prelude::*;

#[component]
pub fn RequestBodyMultipartFieldsPanel(params: ReadSignal<RequestParams>) -> impl IntoView {
    let i18n = use_i18n();

    view! {
        <PropertyEditor
            key_label=move || t_display!(i18n, rest_client_multipart_field_name).to_string()
            value_label=move || t_display!(i18n, rest_client_multipart_field_value).to_string()
            items=move || params.read_untracked().body_multipart().get().vec_owned()
            on_add=move |v:(String, String)| {
                if !v.0.trim().is_empty() {
                    params.read_untracked().set_body_multipart().write().push(RequestBodyMultipartValue::new(v.0, v.1));
                }
            }
            on_delete=move |id:String| {
                params.read_untracked().set_body_multipart().write().remove_by_id(id);
            }
            on_change_key=move |v: (String, String)| {
                params.read_untracked().set_body_multipart().write().iter_mut()
                    .filter(|fv|*fv.id() == v.0)
                    .for_each(|fv| {fv.set_name().set(v.1.to_owned())});
            }
            on_change_value=move |v: (String, String)| {
                params.read_untracked().set_body_multipart().write().iter_mut()
                    .filter(|fv|*fv.id() == v.0)
                    .for_each(|fv| {fv.set_value().set(v.1.to_owned())});
            }
        />
    }
}
