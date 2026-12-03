use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlInputElement, wasm_bindgen::JsCast};

use crate::{
    components::ui::button::{Button, ButtonColor, ButtonHeight, ButtonWidth},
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
        <div class="flex flex-col gap-y-2">
            <div class="relative flex w-full gap-x-1 md:gap-x-2">
                <input
                    class="border-b-2 px-1 md:px-2 h-8 outline-none bg-white text-gray-700 placeholder:text-gray-500
                        dark:bg-dark-bg dark:text-gray-50 dark:border-gray-700 sm:min-w-36"
                    type="text"
                    prop:value=move || draft_name.get()
                    placeholder=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                    title=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                    on:input=move |event| set_draft_name.set(event_target_value(&event))
                />
                <label
                    class="relative w-full flex items-center h-8 px-1 md:px-2 border-b-2 border-gray-300 dark:border-gray-700 cursor-pointer
                        text-gray-700 dark:text-gray-50 bg-white dark:bg-dark-bg"
                    title=move || t_string!(i18n, rest_client_multipart_pick_title).to_owned()
                >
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
                    <input
                        class="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                        type="file"
                        on:change=on_draft_pick
                    />
                </label>
                <Button
                    label=move || "+".to_owned()
                    title=move || t_string!(i18n, rest_client_multipart_add_file).to_owned()
                    class_name="absolute right-0 top-0 text-bold w-8 px-2".to_owned()
                    button_width=ButtonWidth::Custom
                    button_height=ButtonHeight::Custom
                    color=ButtonColor::Success
                    loading=move || false
                    disabled=move || {
                        draft_name.read().trim().is_empty() || draft_bytes.read().is_none()
                    }
                    on_click=on_add
                />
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
                        <div class="relative group flex gap-x-1 md:gap-x-2">
                            <input
                                class="border-b-2 px-1 md:px-2 h-8 outline-none bg-white text-gray-700 placeholder:text-gray-500
                                    dark:bg-dark-bg dark:text-gray-50 dark:border-gray-700 sm:min-w-36"
                                type="text"
                                prop:value=move || name.get()
                                placeholder=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                                title=move || t_string!(i18n, rest_client_multipart_part_name).to_owned()
                                on:input=on_name_input
                            />
                            <label
                                class="relative w-full flex items-center h-8 px-1 md:px-2 border-b-2 border-gray-300 dark:border-gray-700 cursor-pointer
                                    text-gray-700 dark:text-gray-50 bg-white dark:bg-dark-bg"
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
                                <input
                                    class="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                                    type="file"
                                    on:change=on_row_pick
                                />
                            </label>
                            <Button
                                label=move || "x".to_owned()
                                title=move || t_string!(i18n, rest_client_multipart_remove_file).to_owned()
                                class_name="absolute right-0 top-0 hidden group-hover:block text-bold w-8 px-2 text-gray-500 hover:text-danger".to_owned()
                                button_width=ButtonWidth::Custom
                                button_height=ButtonHeight::Custom
                                color=ButtonColor::Custom
                                loading=move || false
                                disabled=move || false
                                on_click=on_remove
                            />
                        </div>
                    }
                }
            />
        </div>
    }
}
