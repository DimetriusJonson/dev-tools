use leptos::{html, prelude::*};

#[component]
pub fn FileInput(node_ref: NodeRef<html::Input>) -> impl IntoView {
    view! {
        // The native input stays readable, but its button is redrawn as the same pill the
        // other quiet actions use; the file name the browser prints inherits the row's text.
        <input node_ref=node_ref type="file" class="
            cursor-pointer file:cursor-pointer
            block
            w-full
            text-[13px]
            font-semibold
            text-ink-muted
            file:mr-3
            file:rounded-full
            file:border-0
            file:bg-secondary
            file:px-4
            file:py-1.5
            file:text-[13px]
            file:font-bold
            file:text-secondary-ink
            hover:file:bg-secondary-hover"
            />
    }
}
