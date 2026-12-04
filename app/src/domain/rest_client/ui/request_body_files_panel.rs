use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlInputElement, wasm_bindgen::JsCast};

use crate::{
    components::ui::icon_button::{IconButton, IconButtonColor},
    domain::rest_client::model::{
        request_body_multipart::RequestFileRow, request_params::RequestParams,
    },
    i18n::*,
};

/// Reads a picked file into memory; the bytes stay in the browser session only, while
/// the stored row keeps the part name and the filename. After a reload the bytes are
/// gone, so the file part has to be picked again.
fn read_file_bytes<F>(file: web_sys::File, on_bytes: F)
where
    F: FnOnce(String, Vec<u8>) + 'static,
{
    let filename = file.name();
    spawn_local(async move {
        let blob: web_sys::Blob = file.unchecked_into();
        let Ok(buffer) = JsFuture::from(blob.array_buffer()).await else {
            return;
        };
        let Ok(buffer) = buffer.dyn_into::<web_sys::js_sys::ArrayBuffer>() else {
            return;
        };
        on_bytes(filename, web_sys::js_sys::Uint8Array::new(&buffer).to_vec());
    });
}

/// The picked file of a `change` event; the input is cleared so the same file can be
/// picked again and still fire the event.
fn picked_file(event: &web_sys::Event) -> Option<web_sys::File> {
    let input = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok())?;
    let file = input.files().and_then(|files| files.get(0));
    input.set_value("");
    file
}

/// Default part name for a newly picked file: the filename without its extension.
fn file_stem(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(stem, _)| stem.to_owned())
        .unwrap_or_else(|| filename.to_owned())
}

/// Writes through the outer signal so the collection is stored again: a row's own
/// signals do not notify it.
fn update_row(params: ReadSignal<RequestParams>, id: String, update: impl FnOnce(&RequestFileRow)) {
    params.read_untracked().set_multipart_files().update(move |rows| {
        if let Some(row) = rows.iter_mut().find(|row| *row.id() == id) {
            update(row);
        }
    });
}

#[component]
pub fn RequestBodyFilesPanel(params: ReadSignal<RequestParams>) -> impl IntoView {
    let i18n = use_i18n();

    let (draft_name, set_draft_name) = signal(String::new());
    let (draft_filename, set_draft_filename) = signal(String::new());
    // `None` means nothing is picked yet, so an empty file is still a valid pick.
    let (draft_bytes, set_draft_bytes) = signal(Option::<Vec<u8>>::None);

    let on_draft_pick = move |event: web_sys::Event| {
        let Some(file) = picked_file(&event) else {
            return;
        };

        read_file_bytes(file, move |filename, bytes| {
            if draft_name.get_untracked().trim().is_empty() {
                set_draft_name.set(file_stem(&filename));
            }
            set_draft_filename.set(filename);
            set_draft_bytes.set(Some(bytes));
        });
    };

    let on_add = move |_| {
        let name = draft_name.get_untracked().trim().to_owned();
        let Some(bytes) = draft_bytes.get_untracked() else {
            return;
        };
        if name.is_empty() {
            return;
        }

        let row = RequestFileRow::new(name, draft_filename.get_untracked(), bytes);
        params.read_untracked().set_multipart_files().write().push(row);

        set_draft_name.set(String::new());
        set_draft_filename.set(String::new());
        set_draft_bytes.set(None);
    };

    view! {
        <div class="flex flex-col overflow-hidden rounded-lg border border-line bg-surface">
            <div class="flex items-center gap-2 border-b border-line p-2">
                <input
                    class="h-9 min-w-0 flex-1 rounded-md border-r border-line bg-transparent px-3 \
                        text-[13px] font-semibold text-ink outline-none placeholder:text-ink-muted \
                        focus-visible:bg-surface-alt"
                    type="text"
                    prop:value=move || draft_name.get()
                    placeholder=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                    title=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                    on:input=move |event| set_draft_name.set(event_target_value(&event))
                />
                <label
                    class="relative flex h-9 min-w-0 flex-[2] cursor-pointer items-center rounded-md px-3 \
                        text-[13px] text-ink hover:bg-surface-alt"
                    class:text-danger=move || !draft_filename.get().is_empty()
                    title=move || t_string!(i18n, rest_client_multipart_pick_title).to_owned()
                >
                    <span class="flex min-w-0 items-center gap-2 truncate">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                            class="h-[15px] w-[15px] shrink-0 text-ink-muted"
                        >
                            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"></path>
                            <path d="M14 2v6h6"></path>
                        </svg>
                        <span class="truncate">
                            {move || {
                                let filename = draft_filename.get();
                                if filename.is_empty() {
                                    t_string!(i18n, rest_client_multipart_no_file).to_owned()
                                } else {
                                    filename
                                }
                            }}
                        </span>
                    </span>
                    <input
                        class="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                        type="file"
                        on:change=on_draft_pick
                    />
                </label>
                <IconButton
                    label=move || t_string!(i18n, rest_client_multipart_add_file).to_owned()
                    color=IconButtonColor::Accent
                    disabled=Signal::derive(move || {
                        draft_name.read().trim().is_empty() || draft_bytes.read().is_none()
                    })
                    on_click=Callback::new(on_add)
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"
                        stroke-linecap="round" aria-hidden="true"
                    >
                        <path d="M12 5v14"></path>
                        <path d="M5 12h14"></path>
                    </svg>
                </IconButton>
            </div>

            <For
                each=move || params.read_untracked().multipart_files().get().vec_owned()
                key=|row| row.id().to_owned()
                children=move |row| {
                    let id = row.id().to_owned();
                    let name = row.name();
                    let filename = row.filename();
                    let path = row.path();
                    let loaded = row.loaded();

                    let on_name_input = {
                        let id = id.to_owned();
                        move |event: web_sys::Event| {
                            update_row(params, id.to_owned(), |row| {
                                row.set_name().set(event_target_value(&event));
                            });
                        }
                    };

                    let on_row_pick = {
                        let id = id.to_owned();
                        move |event: web_sys::Event| {
                            let Some(file) = picked_file(&event) else {
                                return;
                            };
                            let id = id.to_owned();
                            read_file_bytes(file, move |filename, bytes| {
                                update_row(params, id.to_owned(), |row| {
                                    row.set_file(filename, bytes);
                                });
                            });
                        }
                    };

                    let on_remove = {
                        let id = id.to_owned();
                        move |_| {
                            params
                                .read_untracked()
                                .set_multipart_files()
                                .write()
                                .remove_by_id(id.to_owned());
                        }
                    };

                    view! {
                        <div class="group relative flex items-center border-b border-line">
                            <input
                                class="h-9 min-w-0 flex-1 rounded-md border-r border-line bg-transparent px-3 \
                                    text-[13px] font-semibold text-ink outline-none placeholder:text-ink-muted \
                                    focus-visible:bg-surface-alt"
                                type="text"
                                prop:value=move || name.get()
                                placeholder=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                                title=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                                on:input=on_name_input
                            />
                            <label
                                class="relative flex h-9 min-w-0 flex-[2] cursor-pointer items-center px-3 pr-9 \
                                    text-[13px] text-ink hover:bg-surface-alt"
                                class:text-danger=move || !name.get().trim().is_empty() && !loaded.get()
                                title=move || {
                                    if !name.get().trim().is_empty() && !loaded.get() {
                                        t_display!(i18n, rest_client_multipart_file_missing, name = name.get()).to_string()
                                    } else {
                                        let path = path.get();
                                        if path.is_empty() {
                                            t_string!(i18n, rest_client_multipart_pick_title).to_owned()
                                        } else {
                                            path
                                        }
                                    }
                                }
                            >
                                <span class="flex min-w-0 items-center gap-2 truncate">
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                        class="h-[15px] w-[15px] shrink-0 text-ink-muted"
                                    >
                                        <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"></path>
                                        <path d="M14 2v6h6"></path>
                                    </svg>
                                    <span class="truncate">
                                        {move || {
                                            let filename = filename.get();
                                            if filename.is_empty() {
                                                t_string!(i18n, rest_client_multipart_no_file).to_owned()
                                            } else {
                                                filename
                                            }
                                        }}
                                    </span>
                                </span>
                                <input
                                    class="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                                    type="file"
                                    on:change=on_row_pick
                                />
                            </label>
                            <button
                                type="button"
                                title=move || t_string!(i18n, rest_client_multipart_remove_file).to_owned()
                                aria-label=move || t_string!(i18n, rest_client_multipart_remove_file).to_owned()
                                class="absolute right-1.5 top-1/2 flex h-7 w-7 -translate-y-1/2 items-center justify-center \
                                    rounded-md text-ink-faint opacity-0 transition-all duration-150 hover:scale-110 \
                                    hover:text-danger focus-visible:opacity-100 group-hover:opacity-100"
                                on:click=on_remove
                            >
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                    stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                    class="h-[15px] w-[15px]"
                                >
                                    <path d="M3 6h18"></path>
                                    <path d="M19 21v-2a2 2 0 0 0-2-2H7a2 2 0 0 0-2 2v2"></path>
                                    <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"></path>
                                </svg>
                            </button>
                        </div>
                    }
                }
            />
        </div>
    }
}
