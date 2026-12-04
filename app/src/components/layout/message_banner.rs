use std::time::Duration;

use leptos::prelude::*;
use web_sys::{HtmlElement, wasm_bindgen::JsCast};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum MessageBannerState {
    InShow,
    InHide,
    #[default]
    None,
}

#[derive(Debug, Clone)]
struct MessageBannerItem {
    pub id: String,
    pub msg: String,
    pub kind: String,
    // Kept out of the list signal: a state change must re-style the node that is already
    // mounted, otherwise the item is rebuilt mid-transition and `transitionend` never fires.
    // `ArcRwSignal` rather than `RwSignal`: the item is created in the caller's reactive owner
    // (a page), so an arena signal would be disposed on navigation and setting it would panic,
    // leaving the banner stuck forever.
    pub state: ArcRwSignal<MessageBannerState>,
}

#[derive(Clone, Copy)]
pub struct Messages(RwSignal<Vec<MessageBannerItem>>);

#[component]
pub fn MessageBanner() -> impl IntoView {
    let messages = Messages(RwSignal::new(Vec::<MessageBannerItem>::new()));

    provide_context(messages);

    view! {

        <div
            class="pointer-events-none fixed bottom-5 left-1/2 z-[100] flex w-full max-w-md -translate-x-1/2 flex-col items-center gap-2 px-4"
            class:hidden=move || messages.0.read().is_empty()
        >
            <For
                each=move || messages.0.get()
                key=|msg| msg.id.clone()
                children=move |msg| {
                    let state = msg.state.clone();
                    let state_hide = state.clone();
                    let state_show = state.clone();
                    let state_end = state.clone();
                    let hide_id = msg.id.to_owned();
                    let end_id = msg.id.to_owned();

                    view! {
                        <p
                            class:messagebanner=move || state_hide.get() == MessageBannerState::InHide
                            class:messagebanner-show=move || state_show.get() == MessageBannerState::InShow
                            on:transitionend=move |event| {
                                // The close button scales on hover, so its transitions bubble here too.
                                let target = event_target::<HtmlElement>(&event);
                                let current = event.current_target()
                                    .and_then(|t| t.dyn_into::<HtmlElement>().ok());
                                if Some(&target) != current.as_ref() {
                                    return;
                                }

                                match state_end.get() {
                                    MessageBannerState::InShow => {
                                        state_end.set(MessageBannerState::None);
                                    }
                                    MessageBannerState::InHide => {
                                        messages.0.update(|list| list.retain(|m| m.id != end_id));
                                    }
                                    MessageBannerState::None => (),
                                }
                            }
                        >
                            <span class={format!("pointer-events-auto relative flex w-full items-center rounded-xl border px-4 py-3 text-sm font-semibold shadow-xl {}", msg_style(&msg))}>
                                <span class="min-w-0 flex-1 break-words px-7 text-center">{msg.msg.to_owned()}</span>
                                <button
                                    aria-label="x"
                                    class="absolute right-2 top-1/2 flex h-5 w-5 -translate-y-1/2 items-center justify-center rounded-md opacity-70 transition-all duration-150 hover:scale-110 hover:opacity-100 active:scale-95 cursor-pointer"
                                    on:click=move |_| set_message_state(MessageBannerState::InHide, &hide_id, messages)
                                >"\u{00D7}"</button>
                            </span>
                        </p>
                    }
                }
            />
        </div>
    }
}

pub fn show_info(msg: String, messages: Messages) {
    show_message(msg, "INFO".to_string(), Duration::from_millis(5000), messages);
}

pub fn show_warning(msg: String, messages: Messages) {
    show_message(msg, "WARNING".to_string(), Duration::from_millis(5000), messages);
}

pub fn show_error(msg: String, messages: Messages) {
    show_message(msg, "ERROR".to_string(), Duration::from_millis(30000), messages);
}

pub fn show_server_error(err: ServerFnError, messages: Messages) {
    let msg = match err {
        ServerFnError::ServerError(msg) => msg,
        _ => err.to_string(),
    };

    show_message(msg, "ERROR".to_string(), Duration::from_millis(30000), messages);
}

fn show_message(msg: String, kind: String, active_time: Duration, messages: Messages) {
    use uuid::Uuid;

    let id = Uuid::new_v4().to_string();
    messages.0.write().push(MessageBannerItem {
        id: id.to_owned(),
        msg,
        kind,
        state: ArcRwSignal::new(MessageBannerState::InHide),
    });

    let cloned_id = id.to_owned();
    set_timeout(
        move || set_message_state(MessageBannerState::InHide, &cloned_id, messages),
        active_time,
    );

    set_timeout(
        move || set_message_state(MessageBannerState::InShow, &id, messages),
        Duration::from_millis(50),
    );
}

fn set_message_state(state: MessageBannerState, id: &str, messages: Messages) {
    let item_state = messages.0.read().iter().find(|m| m.id == id).map(|m| m.state.clone());

    if let Some(item_state) = item_state {
        item_state.set(state);
    }
}

fn msg_style(msg: &MessageBannerItem) -> String {
    if msg.kind == "INFO" {
        return "border-emerald-400/50 bg-emerald-600 text-white".to_owned();
    }

    if msg.kind == "WARNING" {
        return "border-primary/50 bg-primary text-primary-ink".to_owned();
    }

    "border-red-500/60 bg-red-800 text-white".to_owned()
}
