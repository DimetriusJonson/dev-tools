use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use model::global_vars::{GlobalVarDto, GlobalVarInput};

use crate::common::global_vars::{
    create_var, delete_var, describe_var_error, load_vars, reveal_secret, secrets_supported,
    update_var,
};
use crate::common::ui_utils::copy_to_clipboard;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::ui::icon_button::{IconButton, IconButtonColor, IconButtonSize};
use crate::components::ui::text_input::TextInput;
use crate::i18n::*;

const REVEAL_TIMEOUT: Duration = Duration::from_secs(15);
/// What a secure row shows instead of its value until the eye is pressed.
const SECRET_DOTS: &str = "••••••";

fn template_for(name: &str) -> String {
    format!("{{{{ {name} }}}}")
}

/// One row with the transient state of its controls: the reason its name was refused,
/// whether its secret is on screen, and whether a destructive action is confirmed.
#[derive(Clone, Debug, PartialEq)]
struct VarRow {
    var: GlobalVarDto,
    name_error: Option<String>,
    revealing: bool,
    revealed: Option<String>,
    /// Counts the reveals of this row, so a timer from an older one cannot close a
    /// secret that was shown again.
    reveal_seq: u64,
    confirming_delete: bool,
    confirming_plain: bool,
}

impl VarRow {
    fn new(var: GlobalVarDto) -> Self {
        Self {
            var,
            name_error: None,
            revealing: false,
            revealed: None,
            reveal_seq: 0,
            confirming_delete: false,
            confirming_plain: false,
        }
    }
}

type I18n = leptos_i18n::I18nContext<Locale>;

/// Everything the rows share: the list, the capabilities and the callbacks that write
/// it. Copy, so each table row can take it without a clone dance.
#[derive(Clone, Copy)]
struct VarsUi {
    rows: ReadSignal<Vec<VarRow>>,
    set_rows: WriteSignal<Vec<VarRow>>,
    secures: ReadSignal<bool>,
    i18n: I18n,
    messages: Messages,
}

impl VarsUi {
    fn vars(&self) -> Vec<GlobalVarDto> {
        self.rows.get_untracked().into_iter().map(|row| row.var).collect()
    }

    fn row(&self, id: &str) -> Option<VarRow> {
        self.rows.get_untracked().into_iter().find(|row| row.var.id == id)
    }

    fn apply(&self, var: GlobalVarDto) {
        self.set_rows.update(|rows| {
            match rows.iter_mut().find(|row| row.var.id == var.id) {
                Some(row) => {
                    row.var = var;
                    row.name_error = None;
                }
                None => rows.push(VarRow::new(var)),
            }
            rows.sort_by(|left, right| {
                left.var.name.to_lowercase().cmp(&right.var.name.to_lowercase())
            });
        });
    }

    fn update_row(&self, id: &str, change: impl FnOnce(&mut VarRow)) {
        self.set_rows.update(|rows| {
            if let Some(row) = rows.iter_mut().find(|row| row.var.id == id) {
                change(row);
            }
        });
    }

    /// Writes a variable back. A refused name stays in the cell; every other failure is
    /// a banner, because it is not about the field being edited.
    fn save(&self, id: String, input: GlobalVarInput) {
        let ui = *self;
        // A revealed secret is edited in place, so the cell has to keep what was typed
        // rather than fall back to the value that was revealed before the edit.
        let typed = input.value.clone();
        let secure = input.secure;
        spawn_local(async move {
            let vars = ui.vars();
            match update_var(&vars, &id, &input, ui.secures.get_untracked()).await {
                Ok(var) => {
                    ui.apply(var);
                    if secure && let Some(value) = typed {
                        ui.update_row(&id, |row| row.revealed = Some(value));
                    }
                }
                Err(error) if error.is_name_error() => {
                    let message = describe_var_error(ui.i18n, &error);
                    ui.update_row(&id, |row| row.name_error = Some(message));
                }
                Err(error) => show_error(describe_var_error(ui.i18n, &error), ui.messages),
            }
        });
    }

    fn rename(&self, id: String, name: String) {
        let Some(existing) = self.row(&id) else { return };
        if existing.var.name == name {
            return;
        }
        let secure = existing.var.secure;
        self.save(id, GlobalVarInput { name, secure, value: None });
    }

    fn set_value(&self, id: String, value: String) {
        let Some(existing) = self.row(&id) else { return };
        let secure = existing.var.secure;
        self.save(id, GlobalVarInput { name: existing.var.name, secure, value: Some(value) });
    }

    fn set_secure(&self, id: String, secure: bool) {
        let Some(existing) = self.row(&id) else { return };
        self.save(id, GlobalVarInput { name: existing.var.name, secure, value: None });
    }

    fn delete(&self, id: String) {
        let ui = *self;
        spawn_local(async move {
            let Some(var) = ui.row(&id).map(|row| row.var) else { return };
            match delete_var(&var).await {
                Ok(()) => ui.set_rows.update(|rows| rows.retain(|row| row.var.id != id)),
                Err(error) => show_error(describe_var_error(ui.i18n, &error), ui.messages),
            }
        });
    }

    fn reveal(&self, id: String) {
        let ui = *self;
        if ui.row(&id).map(|row| row.revealing).unwrap_or_default() {
            ui.update_row(&id, |row| {
                row.revealing = false;
                row.revealed = None;
            });
            return;
        }

        let Some(name) = ui.row(&id).map(|row| row.var.name) else { return };
        spawn_local(async move {
            match reveal_secret(&name).await {
                Ok(value) => {
                    let mut seq = 0;
                    ui.update_row(&id, |row| {
                        row.reveal_seq += 1;
                        seq = row.reveal_seq;
                        row.revealing = true;
                        row.revealed = Some(value);
                    });

                    // The open secret closes on its own, but only if it is still the one
                    // this timer was set for: hiding and showing the value again starts a
                    // newer sequence that must outlive this older timer.
                    let _ = leptos::leptos_dom::helpers::set_timeout_with_handle(
                        move || {
                            ui.update_row(&id, |row| {
                                if row.reveal_seq == seq {
                                    row.revealing = false;
                                    row.revealed = None;
                                }
                            });
                        },
                        REVEAL_TIMEOUT,
                    );
                }
                Err(error) => show_error(describe_var_error(ui.i18n, &error), ui.messages),
            }
        });
    }

    fn copy(&self, name: String) {
        copy_to_clipboard(&template_for(&name));
        show_info(t_string!(self.i18n, vars_template_copied).to_owned(), self.messages);
    }
}

#[component]
pub fn GlobalVarsPage() -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Cant get messages context!");

    let (rows, set_rows) = signal(Vec::<VarRow>::new());
    let (secures, set_secures) = signal(false);
    let (loaded, set_loaded) = signal(false);
    let (busy, set_busy) = signal(false);

    let (draft_name, set_draft_name) = signal("".to_owned());
    let (draft_value, set_draft_value) = signal("".to_owned());
    let draft_secure = RwSignal::new(false);
    let (draft_error, set_draft_error) = signal("".to_owned());

    let ui = VarsUi { rows, set_rows, secures, i18n, messages };

    Effect::new(move |_| {
        spawn_local(async move {
            set_secures.set(secrets_supported().await);
            match load_vars().await {
                Ok(vars) => set_rows.set(vars.into_iter().map(VarRow::new).collect()),
                Err(error) => show_error(describe_var_error(i18n, &error), messages),
            }
            set_loaded.set(true);
        });
    });

    let on_create = move |_| {
        let name = draft_name.get_untracked();
        let value = draft_value.get_untracked();
        let secure = draft_secure.get_untracked();
        let vars = ui.vars();
        let supported = secures.get_untracked();

        spawn_local(async move {
            set_busy.set(true);
            let input = GlobalVarInput { name, secure, value: Some(value) };
            match create_var(&vars, &input, supported).await {
                Ok(var) => {
                    ui.apply(var);
                    set_draft_name.set(String::new());
                    set_draft_value.set(String::new());
                    set_draft_error.set(String::new());
                }
                Err(error) if error.is_name_error() => {
                    set_draft_error.set(describe_var_error(i18n, &error))
                }
                Err(error) => show_error(describe_var_error(i18n, &error), messages),
            }
            set_busy.set(false);
        });
    };

    view! {
        <section class="mx-auto flex w-full max-w-5xl flex-col gap-3 px-4 py-4 text-[15px]">
            <section class="fade-in flex flex-col gap-4 rounded-2xl border border-line bg-surface p-5 shadow-panel sm:flex-row sm:items-center sm:justify-between">
                <div class="flex min-w-0 items-center gap-4">
                    <span class="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-primary text-primary-ink">
                        <svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                            stroke-linecap="round" stroke-linejoin="round"
                        >
                            <path d="M8 3H7a2 2 0 0 0-2 2v3a2 2 0 0 1-2 2 2 2 0 0 1 2 2v3a2 2 0 0 0 2 2h1"></path>
                            <path d="M16 3h1a2 2 0 0 1 2 2v3a2 2 0 0 0 2 2 2 2 0 0 0-2 2v3a2 2 0 0 1-2 2h-1"></path>
                        </svg>
                    </span>
                    <div class="min-w-0">
                        <h1 class="text-xl font-bold text-ink">
                            {move || t_string!(i18n, vars_title).to_string()}
                        </h1>
                        <p class="mt-1 max-w-2xl text-[13px] leading-relaxed text-ink-muted">
                            {move || t_string!(i18n, vars_description).to_string()}
                        </p>
                    </div>
                </div>
            </section>

            <div class="overflow-x-auto rounded-2xl border border-line bg-surface shadow-panel">
                <table class="w-full min-w-[560px] table-fixed text-[13px]">
                    <thead class="text-left">
                        <tr class="border-b border-line bg-surface-alt">
                            <th class="px-3 py-2 w-12"></th>
                            <th class="px-3 py-2 w-[30%] text-[12px] font-bold uppercase text-ink-faint">{move || t_string!(i18n, vars_name).to_string()}</th>
                            <th class="px-3 py-2 text-[12px] font-bold uppercase text-ink-faint">{move || t_string!(i18n, vars_value).to_string()}</th>
                            <th class="px-3 py-2 w-40"></th>
                        </tr>
                    </thead>
                    <tbody>
                        <Show when=move || loaded.get() && rows.get().is_empty()>
                            <tr>
                                <td colspan="4" class="px-3 py-3 text-center text-[13px] text-ink-muted">
                                    {move || t_string!(i18n, vars_empty).to_string()}
                                </td>
                            </tr>
                        </Show>
                        // The rows wait for the capabilities: until they arrive a secure
                        // value would look like an empty plain one and could be overwritten.
                        <Show when=move || loaded.get()>
                            <For each=move || rows.get() key=|row| row.var.id.clone() let:row>
                                <VarTableRow row ui />
                            </For>
                        </Show>
                    </tbody>
                </table>
            </div>

            <div class="flex flex-wrap items-center gap-2 rounded-2xl border border-line bg-surface p-4 shadow-panel">
                <Show when=move || secures.get()>
                    <LockToggle secure=draft_secure title=move || t_string!(i18n, vars_secure_hint).to_string() />
                </Show>
                <TextInput
                    name="new-var-name".to_owned()
                    class_name="h-10 min-w-48 flex-1 rounded-md px-3 text-[13px] font-semibold".to_owned()
                    input_type="text".to_owned()
                    placeholder=move || t_string!(i18n, vars_name_placeholder).to_string()
                    value=draft_name
                    set_value=set_draft_name
                    on_change=move |_| set_draft_error.set(String::new())
                />
                <TextInput
                    name="new-var-value".to_owned()
                    class_name="h-10 w-full flex-[2] rounded-md px-3 text-[13px]".to_owned()
                    input_type="text".to_owned()
                    placeholder=move || t_string!(i18n, vars_value_placeholder).to_string()
                    value=draft_value
                    set_value=set_draft_value
                    on_press_enter=move |_| on_create(())
                />
                <IconButton
                    label=move || t_string!(i18n, vars_add).to_string()
                    color=IconButtonColor::Accent
                    size=IconButtonSize::Md
                    disabled=Signal::derive(move || busy.get())
                    on_click=Callback::new(move |_| on_create(()))>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                        stroke-linecap="round" stroke-linejoin="round"
                    >
                        <path d="M12 5v14"></path>
                        <path d="M5 12h14"></path>
                    </svg>
                </IconButton>
            </div>

            <Show when=move || !draft_error.get().is_empty()>
                <p class="rounded-lg bg-danger-bg px-3 py-2 text-[13px] font-semibold text-danger" role="alert">
                    {move || draft_error.get()}
                </p>
            </Show>

            <Show when=move || !secures.get()>
                <p class="text-[13px] text-ink-muted">
                    {move || t_string!(i18n, vars_plain_only_hint).to_string()}
                </p>
            </Show>
        </section>
    }
}

/// A closed lock marks a secure variable, an open one a plain value.
#[component]
fn LockToggle(
    secure: RwSignal<bool>,
    title: impl Fn() -> String + Send + Sync + 'static,
) -> impl IntoView {
    view! {
        <IconButton
            label=title
            color=move || {
                if secure.get() { IconButtonColor::Accent } else { IconButtonColor::Plain }
            }
            size=IconButtonSize::Sm
            pressed=Signal::derive(move || secure.get())
            on_click=Callback::new(move |_| secure.set(!secure.get_untracked()))>
            {move || lock_icon(secure.get())}
        </IconButton>
    }
}

/// A padlock, closed for a secure variable and open for a plain one.
fn lock_icon(closed: bool) -> AnyView {
    if closed {
        view! {
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <rect width="18" height="11" x="3" y="11" rx="2" ry="2"></rect>
                <path d="M7 11V7a5 5 0 0 1 10 0v4"></path>
            </svg>
        }
        .into_any()
    } else {
        view! {
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <rect width="18" height="11" x="3" y="11" rx="2" ry="2"></rect>
                <path d="M7 11V7a5 5 0 0 1 9.9-1"></path>
            </svg>
        }
        .into_any()
    }
}

/// An eye, open while a secret is on screen and struck through while it is hidden.
fn eye_icon(open: bool) -> AnyView {
    if open {
        view! {
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z"></path>
                <circle cx="12" cy="12" r="3"></circle>
            </svg>
        }
        .into_any()
    } else {
        view! {
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <path d="m3 3 18 18"></path>
                <path d="M10.6 5.2A10 10 0 0 1 12 5c6.5 0 10 7 10 7a16 16 0 0 1-2.4 3.3"></path>
                <path d="M6.4 6.4A16 16 0 0 0 2 12s3.5 7 10 7a10 10 0 0 0 4-0.8"></path>
                <path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"></path>
            </svg>
        }
        .into_any()
    }
}

fn copy_icon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round"
        >
            <rect width="14" height="14" x="8" y="8" rx="2" ry="2"></rect>
            <path d="M4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2"></path>
        </svg>
    }
}

fn trash_icon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round"
        >
            <path d="M3 6h18"></path>
            <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"></path>
            <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"></path>
            <path d="M10 11v6"></path>
            <path d="M14 11v6"></path>
        </svg>
    }
}

fn check_icon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round"
        >
            <path d="M20 6 9 17l-5-5"></path>
        </svg>
    }
}

fn cancel_icon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round"
        >
            <path d="M18 6 6 18"></path>
            <path d="m6 6 12 12"></path>
        </svg>
    }
}

#[component]
fn VarTableRow(row: VarRow, ui: VarsUi) -> impl IntoView {
    let i18n = ui.i18n;

    let id = row.var.id.clone();
    let id_value = StoredValue::new(id.clone());
    let initial = row.clone();
    let initial_secure = row.var.secure;
    let row_memo = Memo::new({
        let id = id.clone();
        move |_| {
            ui.rows
                .get()
                .into_iter()
                .find(|row| row.var.id == id)
                .unwrap_or_else(|| initial.clone())
        }
    });

    let name_signal = RwSignal::new(row.var.name);
    let value_signal = RwSignal::new(row.var.value.unwrap_or_default());
    let secure_signal = RwSignal::new(row.var.secure);

    // A write answers with the stored row, so the fields follow it; the comparisons keep
    // the caret in place while the user is still typing.
    Effect::new(move |_| {
        let current = row_memo.get();
        if name_signal.get_untracked() != current.var.name {
            name_signal.set(current.var.name.clone());
        }
        let stored = if current.var.secure {
            current.revealed.clone().unwrap_or_default()
        } else {
            current.var.value.clone().unwrap_or_default()
        };
        if value_signal.get_untracked() != stored {
            value_signal.set(stored);
        }
        if secure_signal.get_untracked() != current.var.secure {
            secure_signal.set(current.var.secure);
        }
    });

    let on_name_change = {
        let id = id.clone();
        Callback::new(move |value: String| ui.rename(id.clone(), value))
    };

    let on_value_change = {
        let id = id.clone();
        Callback::new(move |value: String| ui.set_value(id.clone(), value))
    };

    // Turning the lock on moves the value into the credential store; turning it off
    // copies a secret back into the row, so that asks first.
    let on_lock = {
        let id = id.clone();
        Callback::new(move |_| {
            if secure_signal.get_untracked() {
                ui.update_row(&id, |row| row.confirming_plain = true);
            } else {
                ui.set_secure(id.clone(), true);
            }
        })
    };

    view! {
        <tr class="border-b border-line-soft align-middle transition-colors duration-150 last:border-b-0 hover:bg-row-hover">
            <td class="px-3 py-2">
                <Show
                    when=move || ui.secures.get()
                    fallback=move || view! {
                        <span class="inline-flex h-8 w-8 items-center justify-center text-ink-faint" aria-hidden="true">
                            {move || lock_icon(initial_secure)}
                        </span>
                    }
                >
                    <IconButton
                        label=move || t_string!(i18n, vars_secure_hint).to_string()
                        color=move || {
                            if secure_signal.get() {
                                IconButtonColor::Accent
                            } else {
                                IconButtonColor::Plain
                            }
                        }
                        size=IconButtonSize::Sm
                        pressed=Signal::derive(move || secure_signal.get())
                        on_click=Callback::new(move |_| on_lock.run(()))>
                        {move || lock_icon(secure_signal.get())}
                    </IconButton>
                </Show>
            </td>

            <td class="px-3 py-2">
                <TextInput
                    name=format!("var-name-{}", id_value.get_value())
                    class_name="h-10 w-full rounded-md px-3 text-[13px] font-semibold".to_owned()
                    input_type="text".to_owned()
                    placeholder=move || t_string!(i18n, vars_name_placeholder).to_string()
                    value=name_signal.read_only()
                    set_value=name_signal.write_only()
                    on_change=move |value| on_name_change.run(value)
                />
                <Show when=move || row_memo.get().name_error.is_some()>
                    <p class="pt-1 text-[12px] font-semibold text-danger" role="alert">
                        {move || row_memo.get().name_error.unwrap_or_default()}
                    </p>
                </Show>
            </td>

            <td class="px-3 py-2">
                <Show when=move || row_memo.get().confirming_plain>
                    <div class="mb-1 flex flex-wrap items-center gap-1.5">
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {move || t_string!(i18n, vars_secure_to_plain).to_string()}
                        </span>
                        <IconButton
                            label=move || t_string!(i18n, vars_yes).to_string()
                            color=IconButtonColor::Accent
                            size=IconButtonSize::Sm
                            on_click=Callback::new(move |_| {
                                let id = id_value.get_value();
                                ui.update_row(&id, |row| row.confirming_plain = false);
                                ui.set_secure(id, false);
                            })>
                            {check_icon}
                        </IconButton>
                        <IconButton
                            label=move || t_string!(i18n, vars_no).to_string()
                            color=IconButtonColor::Light
                            size=IconButtonSize::Sm
                            on_click=Callback::new(move |_| {
                                let id = id_value.get_value();
                                ui.update_row(&id, |row| row.confirming_plain = false);
                            })>
                            {cancel_icon}
                        </IconButton>
                    </div>
                </Show>

                <div class="flex items-center gap-2">
                    <Show
                        when=move || {
                            let current = row_memo.get();
                            // A secure row never shows an editable field: on a build without
                            // a credential store its value cannot be read or written, and an
                            // empty input would look like an empty plain value.
                            current.var.secure && !current.revealing
                        }
                        fallback=move || view! {
                            <TextInput
                                name=format!("var-value-{}", id_value.get_value())
                                class_name="h-10 w-full rounded-md px-3 text-[13px]".to_owned()
                                input_type="text".to_owned()
                                placeholder=move || t_string!(i18n, vars_value_placeholder).to_string()
                                value=value_signal.read_only()
                                set_value=value_signal.write_only()
                                on_change=move |value| on_value_change.run(value)
                            />
                        }
                    >
                        <div class="flex h-10 flex-1 items-center rounded-md bg-surface-alt px-3 text-[13px] tracking-widest text-ink-muted">{SECRET_DOTS}</div>
                    </Show>

                    <Show when=move || ui.secures.get() && row_memo.get().var.secure>
                        <IconButton
                            label=move || {
                                if row_memo.get().revealing {
                                    t_string!(i18n, vars_hide).to_string()
                                } else {
                                    t_string!(i18n, vars_reveal).to_string()
                                }
                            }
                            size=IconButtonSize::Sm
                            pressed=Signal::derive(move || row_memo.get().revealing)
                            on_click=Callback::new(move |_| ui.reveal(id_value.get_value()))>
                            {move || eye_icon(row_memo.get().revealing)}
                        </IconButton>
                    </Show>
                </div>
            </td>

            <td class="px-3 py-2">
                <Show
                    when=move || !row_memo.get().confirming_delete
                    fallback=move || view! {
                        <div class="flex items-center gap-1.5">
                            <span class="min-w-0 truncate text-[12px] font-semibold text-danger">
                                {move || t_string!(i18n, vars_delete_confirm).to_string()}
                            </span>
                            <IconButton
                                label=move || t_string!(i18n, vars_delete).to_string()
                                color=IconButtonColor::Danger
                                size=IconButtonSize::Sm
                                on_click=Callback::new(move |_| ui.delete(id_value.get_value()))>
                                {trash_icon}
                            </IconButton>
                            <IconButton
                                label=move || t_string!(i18n, vars_cancel).to_string()
                                color=IconButtonColor::Light
                                size=IconButtonSize::Sm
                                on_click=Callback::new(move |_| {
                                    let id = id_value.get_value();
                                    ui.update_row(&id, |row| row.confirming_delete = false);
                                })>
                                {cancel_icon}
                            </IconButton>
                        </div>
                    }
                >
                    <div class="flex items-center gap-1">
                        <IconButton
                            label=move || t_string!(i18n, vars_copy_template).to_string()
                            color=IconButtonColor::Light
                            size=IconButtonSize::Sm
                            on_click=Callback::new(move |_| {
                                let name = ui
                                    .row(&id_value.get_value())
                                    .map(|row| row.var.name)
                                    .unwrap_or_default();
                                ui.copy(name);
                            })>
                            {copy_icon}
                        </IconButton>
                        <IconButton
                            label=move || t_string!(i18n, vars_delete).to_string()
                            color=IconButtonColor::Danger
                            size=IconButtonSize::Sm
                            on_click=Callback::new(move |_| {
                                let id = id_value.get_value();
                                ui.update_row(&id, |row| row.confirming_delete = true);
                            })>
                            {trash_icon}
                        </IconButton>
                    </div>
                </Show>
            </td>
        </tr>
    }
}
