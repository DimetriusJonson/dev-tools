use crate::i18n::*;
use leptos::prelude::*;
use web_sys::{ClipboardEvent, DragEvent, File, HtmlDivElement, Url};

#[component]
pub fn DragFile(
    #[prop(into)] on_drop_file: Callback<File>,
    #[prop(into)] on_paste_file: Callback<File>,
    /// Runs when the zone itself is clicked, so the page can open its own file picker.
    #[prop(optional)] on_click: Option<Callback<()>>,
) -> impl IntoView {
    let i18n = use_i18n();
    let (img_url, set_img_url) = signal("".to_owned());

    view! {
        <div class="mx-auto w-full max-w-md">
            <div id="dropZone" class="flex min-h-44 w-full cursor-pointer flex-col items-center justify-center
                gap-3 rounded-xl border-2 border-dashed border-line-strong bg-app px-5 py-6 text-center
                transition-all duration-150 ease-in-out
                hover:border-primary hover:bg-dropzone
                active:scale-[0.99] hover:scale-[1.01]"

                on:click=move |_| {
                    if let Some(on_click) = &on_click {
                        on_click.run(());
                    }
                }

                on:dragenter=active_drop_zone_handler
                on:dragover=active_drop_zone_handler
                on:dragleave=deactive_drop_zone_handler

                on:drop=move |event: DragEvent| {
                    deactive_drop_zone_handler(event.clone());

                    if let Some(dt) = event.data_transfer() && let Some(files) = dt.files() && let Some(file) = files.get(0) {
                        on_drop_file.run(file);
                    }
                }

                on:paste=move |event: ClipboardEvent| {
                    if let Some(data) = event.clipboard_data() && let Some(files) = data.files() && let Some(file) = files.get(0){
                        let mime_type = file.type_().to_string();
                        if mime_type.starts_with("image/") {
                            set_img_url.set(Url::create_object_url_with_blob(&file).expect("Failed create url with blob"));
                            on_paste_file.run(file);
                        }
                    }
                }
            >

                <Show
                    when=move || { img_url.get().is_empty() }
                    fallback=move || view! {
                        <img class="max-h-44 w-full object-contain" src=img_url></img>
                    }
                >
                    <span class="flex h-11 w-11 items-center justify-center rounded-xl bg-secondary text-secondary-ink">
                        <svg id="dragImage" class="h-[22px] w-[22px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"></path>
                            <polyline points="17 8 12 3 7 8"></polyline>
                            <line x1="12" y1="3" x2="12" y2="15"></line>
                        </svg>
                    </span>
                    <div id="dragText" class="text-[13px] font-semibold text-ink-muted text-center">
                        <p>{t!(i18n, drag_file_descr_1)}</p>
                        <p>{t!(i18n, drag_file_descr_2)}</p>
                    </div>
                </Show>

            </div>
        </div>
    }
}

fn active_drop_zone_handler(event: DragEvent) {
    event.prevent_default();
    event.stop_propagation();

    if event.target() == event.current_target() {
        let drop_zone = event_target::<HtmlDivElement>(&event);
        drop_zone.class_list().add_1("scale-102").expect("Failed add class to active drop zone");
    }
}

fn deactive_drop_zone_handler(event: DragEvent) {
    event.prevent_default();
    event.stop_propagation();

    if event.target() == event.current_target() {
        let drop_zone = event_target::<HtmlDivElement>(&event);
        drop_zone.class_list().remove_1("scale-102").expect("Failed remove class from active drop zone");
    }
}
