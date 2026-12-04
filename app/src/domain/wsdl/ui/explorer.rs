use std::time::Duration;

use leptos::html::{Div, Input};
use leptos::{ev, leptos_dom, prelude::*};
use web_sys::HtmlElement;
use web_sys::wasm_bindgen::JsCast;

use crate::common::ui_utils::get_browser_height;
use crate::components::ui::icon_button::{IconButton, IconButtonColor};
use crate::components::ui::select_input::{SelectInput, SelectTextSize};
use crate::components::ui::text_input::TextInput;
use crate::domain::rest_client::RequestPopupMenu;
use crate::domain::wsdl::context::WsdlContext;
use crate::domain::wsdl::types::{WsdlFileSummary, WsdlOperation, WsdlService};
use crate::domain::wsdl::ui::overlays::WsdlImportBar;
use crate::domain::wsdl::util::visible_files;
use crate::i18n::*;
use crate::wsdl_warning_line;

/// Opens the popup menu of a row, flipping it upward when the row sits near the bottom.
fn open_menu(
    show: ReadSignal<bool>,
    set_show: WriteSignal<bool>,
    set_bottom: WriteSignal<bool>,
    target: &HtmlElement,
) {
    let rect = target.get_bounding_client_rect();
    let screen_height = get_browser_height().unwrap_or(768.0);
    set_bottom.set((screen_height - rect.y()) < 250.0);

    if show.get_untracked() {
        set_show.set(false);
    } else {
        set_timeout(move || set_show.set(true), Duration::from_millis(250));
    }
}

/// True when `ids` holds the operation the panel has open: the branch that contains it
/// opens itself, so a restored selection is visible without hunting for it.
fn holds_operation(ids: &[String], operation_id: &str) -> bool {
    ids.iter().any(|id| id == operation_id)
}

/// Whether a branch shows its children: a filtered tree is short and partial, so its
/// branches stay open and the manual toggles below keep serving the unfiltered view.
fn branch_open(wsdl: WsdlContext, id: &str, auto: impl FnOnce() -> bool) -> bool {
    if !wsdl.filter.get().trim().is_empty() {
        return true;
    }

    match wsdl.expanded.get().get(id) {
        Some(open) => *open,
        None => auto(),
    }
}

/// Records the state the click leaves, which overrides the auto-open of the selected
/// branch instead of only undoing it. A click while filtering changes nothing: the tree
/// is open because of the filter, so the toggles of the unfiltered view stay untouched.
fn toggle_branch(wsdl: WsdlContext, id: &str, auto: impl FnOnce() -> bool) {
    if !wsdl.filter.get().trim().is_empty() {
        return;
    }

    let open = branch_open(wsdl, id, auto);
    wsdl.expanded.write().insert(id.to_owned(), !open);
}

#[component]
pub fn WsdlProjectSelector(
    #[prop(into)] on_create: Callback<String>,
    #[prop(into)] on_rename: Callback<(String, String)>,
    #[prop(into)] on_delete: Callback<String>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let (menu_show, set_menu_show) = signal(false);
    let (menu_bottom, set_menu_bottom) = signal(false);
    let (edit_mode, set_edit_mode) = signal(false);
    let (edit_name, set_edit_name) = signal(String::new());
    let (old_project, set_old_project) = signal(String::new());
    let edit_name_ref = NodeRef::<Input>::new();
    let menu_ref = NodeRef::<Div>::new();

    let _ = leptos_dom::helpers::window_event_listener(ev::click, move |ev| {
        if let Some(menu_show) = menu_show.try_get()
            && menu_show
        {
            if let Some(Some(target_element)) = menu_ref.try_get()
                && let Some(clicked_target) = ev.target()
            {
                let clicked_node: &web_sys::Node = clicked_target.unchecked_ref();
                if !target_element.contains(Some(clicked_node)) {
                    set_menu_show.set(false);
                }
            }
            return;
        }

        if let Some(edit_mode) = edit_mode.try_get_untracked()
            && edit_mode
            && let Some(Some(target_element)) = edit_name_ref.try_get()
            && let Some(clicked_target) = ev.target()
        {
            let clicked_node: &web_sys::Node = clicked_target.unchecked_ref();
            if !target_element.contains(Some(clicked_node)) {
                set_edit_mode.set(false);
            }
        }
    });

    let focus_input = move || {
        set_timeout(
            move || {
                if let Some(input) = edit_name_ref.get() {
                    let _ = input.focus();
                    input.select();
                    set_menu_show.set(false);
                }
            },
            Duration::from_millis(250),
        );
    };

    view! {
        <div class="flex items-center gap-1">
            <Show when=move || edit_mode.get()
                fallback=move || view! {
                    <SelectInput
                        name="wsdl-project".to_owned()
                        class_name="flex-1".to_owned()
                        text_size=SelectTextSize::Sm
                        label=move || t_string!(i18n, wsdl_projects_label).to_owned()
                        not_selected_text=move || t_string!(i18n, wsdl_no_project).to_owned()
                        options=move || wsdl.projects.get().iter()
                            .map(|project| (Some(project.id.clone()), project.name.clone()))
                            .collect()
                        value=wsdl.project_id.read_only()
                        set_value=wsdl.project_id.write_only()
                        on_change=move |value| wsdl.project_id.set(value)
                    />

                    <div class="relative" node_ref=menu_ref>
                        <IconButton
                            label=move || t_string!(i18n, wsdl_project_menu).to_owned()
                            color=IconButtonColor::Plain
                            on_click=Callback::new(move |e: ev::MouseEvent| {
                                let target = event_target::<HtmlElement>(&e);
                                open_menu(menu_show, set_menu_show, set_menu_bottom, &target);
                            })
                        >
                            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                                <circle cx="5" cy="12" r="1.7"></circle>
                                <circle cx="12" cy="12" r="1.7"></circle>
                                <circle cx="19" cy="12" r="1.7"></circle>
                            </svg>
                        </IconButton>

                        <Show when=move || menu_show.get()>
                            <RequestPopupMenu
                                class_name="absolute right-0 top-full z-50".to_owned()
                                is_bottom=menu_bottom
                                items=move || vec![
                                    ("create", t_string!(i18n, wsdl_create_project), false),
                                    ("rename", t_string!(i18n, wsdl_rename_project), true),
                                    ("delete", t_string!(i18n, wsdl_delete_project), false),
                                ]
                                on_selected=move |val: (&'static str, &'static str)| {
                                    set_menu_show.set(false);
                                    match val.0 {
                                        "create" => {
                                            set_old_project.set(wsdl.project_id.get_untracked());
                                            wsdl.project_id.set(String::new());
                                            set_edit_name.set(String::new());
                                            set_edit_mode.set(true);
                                            focus_input();
                                        }
                                        "rename" => {
                                            let project_id = wsdl.project_id.get_untracked();
                                            if let Some(name) = wsdl.projects.read_untracked()
                                                .iter()
                                                .find(|project| project.id == project_id)
                                                .map(|project| project.name.clone())
                                            {
                                                set_old_project.set(project_id);
                                                set_edit_name.set(name);
                                                set_edit_mode.set(true);
                                                focus_input();
                                            }
                                        }
                                        "delete" => {
                                            let project_id = wsdl.project_id.get_untracked();
                                            if !project_id.is_empty() {
                                                on_delete.run(project_id);
                                            }
                                        }
                                        _ => (),
                                    }
                                }
                            />
                        </Show>
                    </div>
                }>
                <TextInput
                    node_ref=edit_name_ref
                    name="wsdl-project-name".to_owned()
                    class_name="flex-1".to_owned()
                    placeholder=move || t_string!(i18n, wsdl_project_name_placeholder).to_owned()
                    input_type="text".to_owned()
                    value=edit_name
                    set_value=set_edit_name
                    on_change=move |value: String| {
                        let name = value.trim().to_owned();
                        if name.is_empty() {
                            set_edit_mode.set(false);
                            return;
                        }

                        let project_id = wsdl.project_id.get_untracked();

                        if project_id.is_empty() {
                            on_create.run(name);
                        } else {
                            on_rename.run((project_id, name));
                        }
                        set_edit_mode.set(false);
                    }
                    on_cancel_change=move |_| {
                        wsdl.project_id.set(old_project.get_untracked());
                        set_edit_mode.set(false);
                    }
                />
            </Show>
        </div>
    }
}

#[component]
pub fn WsdlOperationRow(operation: WsdlOperation) -> impl IntoView {
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let operation_id = operation.id.clone();
    let active_id = operation.id.clone();
    let bold_id = operation.id.clone();
    let inactive_id = operation.id.clone();
    let hover_id = operation.id.clone();
    let name = operation.name.clone();

    view! {
        <div
            class="flex h-8 min-w-0 cursor-pointer items-center gap-1.5 rounded-md px-1 text-[12px] transition-colors duration-150"
            class=("row-active", move || wsdl.operation_id.get() == active_id)
            class=("font-bold", move || wsdl.operation_id.get() == bold_id)
            class=("font-medium", move || wsdl.operation_id.get() != inactive_id)
            class=(["hover:bg-row-hover"], move || wsdl.operation_id.get() != hover_id)
            on:click=move |_| wsdl.operation_id.set(operation_id.clone())
        >
            <ArrowRightIcon />
            <span class="min-w-0 flex-1 truncate text-ink">{name}</span>
        </div>
    }
}

#[component]
pub fn WsdlServiceRow(service: WsdlService) -> impl IntoView {
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let service_id = service.id.clone();
    let toggle_id = service_id.clone();
    let arrow_id = service_id.clone();

    let operation_ids =
        service.operations.iter().map(|operation| operation.id.clone()).collect::<Vec<_>>();

    let toggle_ids = operation_ids.clone();
    let arrow_ids = operation_ids.clone();

    let is_open = Signal::derive(move || {
        let ids = &arrow_ids;

        branch_open(wsdl, &arrow_id, move || {
            holds_operation(ids, &wsdl.operation_id.get())
        })
    });

    view! {
        <div class="flex flex-col gap-0.5">
            <div
                class="flex h-8 min-w-0 cursor-pointer items-center gap-1.5 rounded-md px-1 font-semibold text-ink transition-colors duration-150 hover:bg-row-hover"
                on:click=move |_| {
                    let ids = &toggle_ids;

                    toggle_branch(wsdl, &toggle_id, move || {
                        holds_operation(ids, &wsdl.operation_id.get_untracked())
                    });
                }
            >
                <Chevron open=is_open />
                <ServerIcon />
                <span class="min-w-0 flex-1 truncate text-[12px]">{service.name.clone()}</span>
            </div>

            <Show when=move || is_open.get()>
                <div class="ml-2 flex flex-col gap-0.5 border-l border-line pl-2">
                    {service
                        .operations
                        .iter()
                        .map(|operation| {
                            view! { <WsdlOperationRow operation=operation.clone() /> }
                        })
                        .collect::<Vec<_>>()}
                </div>
            </Show>
        </div>
    }
}

#[component]
pub fn WsdlFileRow(
    file: WsdlFileSummary,
    services: Vec<WsdlService>,
    #[prop(into)] on_execute: Callback<String>,
    #[prop(into)] on_copy_url: Callback<String>,
    #[prop(into)] on_refresh: Callback<String>,
    #[prop(into)] on_delete: Callback<String>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    let file_id = file.id.clone();
    let toggle_file_id = file_id.clone();
    let arrow_file_id = file_id.clone();
    let url = file.source_url.clone();
    let name = file.name.clone();
    let has_warning = !file.warnings.is_empty();
    let warning = file
        .warnings
        .iter()
        .map(|text| wsdl_warning_line!(i18n, text))
        .collect::<Vec<_>>()
        .join("\n");

    let operation_ids = services
        .iter()
        .flat_map(|service| service.operations.iter().map(|operation| operation.id.clone()))
        .collect::<Vec<_>>();

    let toggle_ids = operation_ids.clone();
    let arrow_ids = operation_ids.clone();
    let active_ids = operation_ids.clone();
    let menu_ids = operation_ids.clone();

    let (menu_show, set_menu_show) = signal(false);
    let (menu_bottom, set_menu_bottom) = signal(false);
    let menu_ref = NodeRef::<Div>::new();

    let on_menu_selected = Callback::new({
        let on_execute = on_execute.clone();
        let on_copy_url = on_copy_url.clone();
        let on_refresh = on_refresh.clone();
        let url = url.clone();
        let file_id = file_id.clone();

        move |val: (&'static str, &'static str)| {
            set_menu_show.set(false);
            match val.0 {
                "execute" => on_execute.run(file_id.clone()),
                "copy_url" => on_copy_url.run(url.clone()),
                "refresh" => on_refresh.run(file_id.clone()),
                "delete" => wsdl.deleting_file.set(file_id.clone()),
                _ => (),
            }
        }
    });

    let on_confirm_delete = Callback::new({
        let on_delete = on_delete.clone();
        let file_id = file_id.clone();

        move |()| {
            wsdl.deleting_file.set(String::new());
            on_delete.run(file_id.clone());
        }
    });

    let _ = leptos_dom::helpers::window_event_listener(ev::click, move |ev| {
        if let Some(menu_show) = menu_show.try_get()
            && menu_show
            && let Some(Some(target_element)) = menu_ref.try_get()
            && let Some(clicked_target) = ev.target()
        {
            let clicked_node: &web_sys::Node = clicked_target.unchecked_ref();
            if !target_element.contains(Some(clicked_node)) {
                set_menu_show.set(false);
            }
        }
    });

    let is_open = Signal::derive(move || {
        let ids = &arrow_ids;

        branch_open(wsdl, &arrow_file_id, move || {
            holds_operation(ids, &wsdl.operation_id.get())
        })
    });

    let is_active =
        Signal::derive(move || holds_operation(&active_ids, &wsdl.operation_id.get()));

    view! {
        <div class="border-b border-line">
            <div
                class="flex min-w-0 cursor-pointer items-center gap-1.5 rounded-md p-1 transition-colors duration-150"
                class=("row-active", is_active)
                class=(["hover:bg-row-hover"], move || !is_active.get())
                on:click=move |_| {
                    let ids = &toggle_ids;

                    toggle_branch(wsdl, &toggle_file_id, move || {
                        holds_operation(ids, &wsdl.operation_id.get_untracked())
                    });
                }
                on:contextmenu=move |ev| {
                    ev.prevent_default();

                    let target = event_target::<HtmlElement>(&ev);
                    open_menu(menu_show, set_menu_show, set_menu_bottom, &target);
                }
            >
                <Chevron open=is_open />
                <FileIcon />

                <span class="min-w-0 flex-1 truncate text-[13px] font-bold text-ink" title=url.clone()>
                    {name.clone()}
                </span>

                <Show when=move || has_warning>
                    <span
                        title=warning.clone()
                        class="shrink-0 text-primary"
                        aria-label=move || t_string!(i18n, wsdl_warnings).to_owned()
                    >
                        <WarningIcon />
                    </span>
                </Show>

                <div class="relative" node_ref=menu_ref on:click=move |e| e.stop_propagation()>
                    <Show when=move || holds_operation(&menu_ids, &wsdl.operation_id.get())>
                        <IconButton
                            label=move || t_string!(i18n, wsdl_file_menu).to_owned()
                            color=IconButtonColor::Plain
                            on_click=Callback::new(move |e: ev::MouseEvent| {
                                e.stop_propagation();
                                let target = event_target::<HtmlElement>(&e);
                                open_menu(menu_show, set_menu_show, set_menu_bottom, &target);
                            })
                        >
                            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                                <circle cx="5" cy="12" r="1.7"></circle>
                                <circle cx="12" cy="12" r="1.7"></circle>
                                <circle cx="19" cy="12" r="1.7"></circle>
                            </svg>
                        </IconButton>
                    </Show>

                    <Show when=move || menu_show.get()>
                        <RequestPopupMenu
                            class_name="absolute right-0 top-full z-50".to_owned()
                            is_bottom=menu_bottom
                            items=move || vec![
                                ("execute", t_string!(i18n, wsdl_execute_file), false),
                                ("copy_url", t_string!(i18n, wsdl_copy_file_url), false),
                                ("refresh", t_string!(i18n, wsdl_refresh_file), true),
                                ("delete", t_string!(i18n, wsdl_delete_file), false),
                            ]
                            on_selected=on_menu_selected
                        />
                    </Show>
                </div>
            </div>

            <Show when=move || wsdl.deleting_file.get() == file_id>
                <div class="fade-in flex items-center gap-2 rounded-md bg-warning-bg px-2 py-1.5 text-[12px]">
                    <span class="min-w-0 flex-1 truncate text-ink">
                        {t_display!(i18n, wsdl_delete_confirm, name = name.clone()).to_string()}
                    </span>
                    <button
                        class="shrink-0 font-bold text-danger transition-colors duration-150 hover:underline"
                        on:click=move |_| on_confirm_delete.run(())
                    >
                        {t_string!(i18n, wsdl_delete_confirm_yes).to_owned()}
                    </button>
                    <button
                        class="shrink-0 font-semibold text-ink-muted transition-colors duration-150 hover:text-ink"
                        on:click=move |_| wsdl.deleting_file.set(String::new())
                    >
                        {t_string!(i18n, wsdl_delete_confirm_no).to_owned()}
                    </button>
                </div>
            </Show>

            <Show when=move || is_open.get()>
                <div class="ml-2 flex flex-col gap-0.5 border-l border-line pl-2">
                    {services
                        .iter()
                        .map(|service| view! { <WsdlServiceRow service=service.clone() /> })
                        .collect::<Vec<_>>()}
                </div>
            </Show>
        </div>
    }
}

#[component]
pub fn WsdlExplorer(
    #[prop(optional)] node_ref: NodeRef<Div>,
    #[prop(into)] on_create_project: Callback<String>,
    #[prop(into)] on_rename_project: Callback<(String, String)>,
    #[prop(into)] on_delete_project: Callback<String>,
    #[prop(into)] on_execute_file: Callback<String>,
    #[prop(into)] on_copy_url: Callback<String>,
    #[prop(into)] on_refresh: Callback<String>,
    #[prop(into)] on_delete_file: Callback<String>,
    #[prop(into)] on_import: Callback<()>,
    #[prop(into)] on_cancel_import: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    view! {
        <div node_ref=node_ref class="flex h-full min-h-0 flex-col gap-3 overflow-hidden rounded-lg border border-line bg-surface shadow-panel">
            <div class="flex flex-col gap-2 p-3">
                <WsdlProjectSelector
                    on_create=on_create_project
                    on_rename=on_rename_project
                    on_delete=on_delete_project
                />

                <WsdlImportBar on_import=on_import on_cancel_import=on_cancel_import />

                <div class="flex items-center gap-1">
                    <TextInput
                        name="wsdl-filter".to_owned()
                        class_name="h-9 flex-1".to_owned()
                        placeholder=move || t_string!(i18n, wsdl_filter_placeholder).to_owned()
                        input_type="text".to_owned()
                        value=wsdl.filter.read_only()
                        set_value=wsdl.filter.write_only()
                    />
                    <Show when=move || !wsdl.filter.get().is_empty()>
                        <IconButton
                            label=move || t_string!(i18n, wsdl_filter_clear).to_owned()
                            color=IconButtonColor::Plain
                            on_click=Callback::new(move |_| wsdl.filter.set(String::new()))
                        >
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"
                                stroke-linecap="round" aria-hidden="true"
                            >
                                <path d="M18 6 6 18"></path>
                                <path d="m6 6 12 12"></path>
                            </svg>
                        </IconButton>
                    </Show>
                </div>
            </div>

            <div class="flex flex-col gap-0.5 px-2 pb-2 min-h-0 flex-1 overflow-y-auto">
                {move || {
                    let filter = wsdl.filter.read().trim().to_lowercase();
                    let files = wsdl.files.read();

                    let shown: Vec<(WsdlFileSummary, Vec<WsdlService>)> = visible_files(
                            &wsdl.project_id.read(),
                            &files,
                        )
                        .into_iter()
                        .map(|file| {
                            let services = file
                                .services
                                .iter()
                                .map(|service| filter_service(service, &filter))
                                .filter(|service| !service.operations.is_empty())
                                .collect::<Vec<_>>();

                            (file.clone(), services)
                        })
                        .filter(|(_, services)| !services.is_empty())
                        .collect();

                    if shown.is_empty() {
                        if filter.is_empty() {
                            return vec![view! {
                                <div class="flex flex-col gap-1 px-3 py-6 text-[13px] font-semibold text-ink-muted">
                                    <p>{t_string!(i18n, wsdl_no_files).to_owned()}</p>
                                    <p class="text-[11px] leading-snug">
                                        {t_string!(i18n, wsdl_empty_hint).to_owned()}
                                    </p>
                                </div>
                            }
                            .into_any()];
                        }

                        return vec![view! {
                            <p class="px-3 py-2 text-sm text-ink-faint">
                                {t_string!(i18n, wsdl_filter_empty).to_owned()}
                            </p>
                        }
                        .into_any()];
                    }

                    shown
                        .into_iter()
                        .map(|(file, services)| {
                            view! {
                                <WsdlFileRow
                                    file=file.clone()
                                    services=services
                                    on_execute=on_execute_file
                                    on_copy_url=on_copy_url
                                    on_refresh=on_refresh
                                    on_delete=on_delete_file
                                />
                            }
                            .into_any()
                        })
                        .collect::<Vec<_>>()
                }}
            </div>
        </div>
    }
}

fn filter_service(service: &WsdlService, filter: &str) -> WsdlService {
    if filter.is_empty() {
        return service.clone();
    }

    let mut shown = service.clone();
    shown.operations = service
        .operations
        .iter()
        .filter(|operation| operation.name.to_lowercase().contains(filter))
        .cloned()
        .collect();
    shown
}

/// The tree's own expand control: it points down while the branch is open, so the state of
/// a branch is readable without reading the label.
#[component]
fn Chevron(#[prop(into)] open: Signal<bool>) -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            class="h-[13px] w-[13px] shrink-0 text-ink-muted transition-transform duration-150"
            class=("-rotate-90", move || !open.get())
        >
            <path d="m6 9 6 6 6-6"></path>
        </svg>
    }
}

/// Marks a row as an operation rather than a branch: the arrow is the only hint at that depth.
#[component]
fn ArrowRightIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            class="h-3 w-3 shrink-0 text-ink-muted"
        >
            <path d="M5 12h14"></path>
            <path d="m12 5 7 7-7 7"></path>
        </svg>
    }
}

#[component]
fn FileIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            class="h-3.5 w-3.5 shrink-0 text-ink-muted"
        >
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"></path>
            <path d="M14 2v6h6"></path>
        </svg>
    }
}

#[component]
fn ServerIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            class="h-[13px] w-[13px] shrink-0 text-ink-muted"
        >
            <rect x="2" y="3" width="20" height="8" rx="2"></rect>
            <rect x="2" y="13" width="20" height="8" rx="2"></rect>
            <path d="M6 7h.01"></path>
            <path d="M6 17h.01"></path>
        </svg>
    }
}

#[component]
fn WarningIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            class="h-3.5 w-3.5"
        >
            <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path>
            <path d="M12 9v4"></path>
            <path d="M12 17h.01"></path>
        </svg>
    }
}
