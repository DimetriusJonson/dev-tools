use crate::{
    components::layout::drag_splitter::DragSplitter,
    domain::rest_client::{
        model::{
            request_params::RequestParams, request_response::RequestResponse,
            rest_client_context::RestClientContext,
        },
        ui::request_params_url::RequestParamsUrl,
    },
    i18n::*,
};
use leptos::{html::Div, prelude::*};

use crate::domain::rest_client::ui::{
    request_params_panel::RequestParamsPanel, request_result_panel::RequestResultPanel,
};

#[component]
pub fn RequestPanel(node_ref: NodeRef<Div>) -> impl IntoView {
    let i18n = use_i18n();
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");

    let (params, _set_params) = signal(RequestParams::new(rc_context.clone()));
    let response = RequestResponse::new(params, rc_context.clone());

    let params_ref = NodeRef::<Div>::new();
    let result_ref = NodeRef::<Div>::new();

    create_request_watcher(params, rc_context.clone(), response.clone());
    create_params_watchers(params, rc_context.clone());

    view! {
        <div node_ref=node_ref class="flex min-h-0 min-w-0 flex-1 flex-col">
            <div class="fade-in flex min-h-0 flex-1 flex-col items-center justify-center gap-3 rounded-lg border border-line bg-surface px-6 text-center shadow-panel"
                class:hidden=move || { rc_context.request.read().id() > 0 }>
                <p class="text-[15px] font-semibold text-ink">{t!(i18n, rest_client_request_not_selected_msg)}</p>
            </div>

            <div class="flex min-h-0 flex-1 flex-col"
                class:hidden=move || { rc_context.request.read().id() == 0 }
                >
                <RequestParamsUrl params set_response=response.write_only() />

                <div class="flex min-h-0 flex-1 flex-col gap-2 md:flex-row md:gap-0">
                    <RequestParamsPanel node_ref=params_ref params />

                    <DragSplitter
                        class_name="hidden md:block".to_owned()
                        target_ref=params_ref
                        second_target_ref=result_ref
                        local_store_prop_name=move || "params_width".to_owned()
                        min_ratio={10.0}
                        max_ratio={90.0}
                        default_ratio={50.0} />

                    <RequestResultPanel response=response.read_only() params node_ref=result_ref />

                </div>
            </div>
        </div>
    }
}

fn create_request_watcher(
    params: ReadSignal<RequestParams>,
    rc_context: RestClientContext,
    response: RequestResponse,
) {
    Effect::watch(
        move || rc_context.request.get(),
        move |value, prev, _| {
            if prev.is_none_or(|prev| {
                value.id() != prev.id()
                    || rc_context.project.read_untracked().parse::<i32>().unwrap_or(0)
                        != prev.project_id()
            }) {
                params.read_untracked().set_url().set(value.url().to_owned());
                params.read_untracked().set_method().set(value.method().to_owned());

                params.read_untracked().read_from_store(rc_context.clone(), value.id());

                if params.read_untracked().save_response().get_untracked() {
                    response.read_from_store(rc_context.clone(), value.id());
                } else {
                    response.clear();
                }
            }
        },
        false,
    );
}

fn create_params_watchers(params: ReadSignal<RequestParams>, rc_context: RestClientContext) {
    Effect::watch(
        move || params.read_untracked().url().get(),
        move |value, prev, _| {
            if prev.is_none_or(|prev| value != prev) {
                rc_context.request.write().set_url(value.to_owned());
            }
        },
        false,
    );

    Effect::watch(
        move || params.read_untracked().method().get(),
        move |value, prev, _| {
            if prev.is_none_or(|prev| value != prev) {
                rc_context.request.write().set_method(value.to_owned());
            }
        },
        false,
    );
}
