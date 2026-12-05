use std::cell::Cell;

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_i18n::I18nContext;
use model::update::{
    DISMISSED_VERSION_KEY, UpdateFailure, UpdateNotes, UpdatePhase, UpdateProgress,
    classify_update_failure, download_percent, is_dismissed_version, update_failure_message,
};

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::tauri_ipc;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::i18n::*;

/// What the banner and the navbar button show, mirrored from the desktop shell.
#[derive(Clone, PartialEq, Eq)]
pub struct UpdateState {
    pub phase: UpdatePhase,
    /// Version announced by the update endpoint, `None` while nothing is known.
    pub version: Option<String>,
    /// Manifest `notes`, the fallback of every locale.
    pub notes: Option<String>,
    /// Localized release notes of `latest.json > notes_i18n`.
    pub notes_i18n: Option<UpdateNotes>,
    /// Download progress in percent; 0 until the endpoint reports a content length.
    pub percent: u64,
}

impl UpdateState {
    fn idle() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            version: None,
            notes: None,
            notes_i18n: None,
            percent: 0,
        }
    }
}

/// Shared between the navbar button and the banner, so one check feeds both.
#[derive(Clone, Copy)]
pub struct UpdateStore {
    state: RwSignal<UpdateState>,
    i18n: I18nContext<Locale>,
    messages: Messages,
}

impl UpdateStore {
    /// Reads the `Messages` context, so it has to run after `<MessageBanner />`.
    pub fn new() -> Self {
        Self {
            state: RwSignal::new(UpdateState::idle()),
            i18n: use_i18n(),
            messages: use_context::<Messages>().expect("Cant get messages context!"),
        }
    }

    /// Updates are a desktop capability: the browser build has no signed artifacts to install.
    pub fn is_supported(&self) -> bool {
        tauri_ipc::is_tauri_runtime()
    }

    /// Reactive lifecycle, read by the banner and by the navbar button.
    pub fn signal(&self) -> RwSignal<UpdateState> {
        self.state
    }

    /// Reads the configured endpoint. Startup checks stay silent: they only raise the banner
    /// when the announced version was not dismissed, while a manual check always answers.
    pub fn check(&self, manual: bool) {
        if !self.is_supported() {
            return;
        }

        let phase = self.state.get().phase;
        if phase.is_busy() || phase == UpdatePhase::Ready {
            return;
        }

        self.state.set(UpdateState {
            phase: UpdatePhase::Checking,
            ..UpdateState::idle()
        });

        let store = *self;
        spawn_local(async move {
            match tauri_ipc::check_update().await {
                Ok(check) => {
                    let Some(update) = check.update else {
                        store.state.set(UpdateState::idle());
                        if manual {
                            show_info(
                                t_display!(
                                    store.i18n,
                                    update_up_to_date_msg,
                                    version = check.current_version
                                )
                                .to_string(),
                                store.messages,
                            );
                        }
                        return;
                    };

                    let dismissed = get_local_store_value(DISMISSED_VERSION_KEY, String::new());
                    if !manual && is_dismissed_version(Some(&dismissed), &update.version) {
                        store.state.set(UpdateState::idle());
                        return;
                    }

                    store.state.update(|state| {
                        state.phase = UpdatePhase::Available;
                        state.version = Some(update.version);
                        state.notes = update.notes;
                        state.notes_i18n = update.notes_i18n;
                        state.percent = 0;
                    });
                }
                Err(err) => store.handle_failure(err, manual),
            }
        });
    }

    /// Downloads and installs the announced release. On Windows the plugin exits the app to run
    /// the installer, so the promise never resolves there and the banner stays on "installing".
    pub fn install(&self) {
        let state = self.state.get();
        if state.phase.is_busy() {
            return;
        }
        let Some(version) = state.version else {
            return;
        };

        self.state.update(|state| {
            state.phase = UpdatePhase::Downloading;
            state.percent = 0;
        });

        let store = *self;
        // Plain counters rather than signals: the callback belongs to the JS channel, which keeps
        // it alive past this scope.
        let received = Cell::new(0_u64);
        let total = Cell::new(0_u64);

        let on_progress = move |progress: UpdateProgress| match progress {
            UpdateProgress::Started { total: size } => {
                total.set(size.unwrap_or(0));
                received.set(0);
                store.state.update(|state| {
                    state.phase = UpdatePhase::Downloading;
                    state.percent = 0;
                });
            }
            UpdateProgress::Progress { chunk } => {
                let done = received.get() + chunk;
                received.set(done);
                let percent = download_percent(done, (total.get() > 0).then_some(total.get()));
                store.state.update(|state| {
                    state.phase = UpdatePhase::Downloading;
                    state.percent = percent;
                });
            }
            UpdateProgress::Finished => store.state.update(|state| {
                state.phase = UpdatePhase::Installing;
                state.percent = 100;
            }),
        };

        spawn_local(async move {
            match tauri_ipc::install_update(&version, on_progress).await {
                Ok(()) => store.state.update(|state| {
                    state.phase = UpdatePhase::Ready;
                    state.percent = 100;
                }),
                Err(err) => store.handle_failure(err, true),
            }
        });
    }

    /// "Not now": hides exactly this version, so the next release is reported again.
    pub fn dismiss(&self) {
        if let Some(version) = self.state.get().version {
            set_local_store_value(DISMISSED_VERSION_KEY, &version);
        }
        self.state.set(UpdateState::idle());
    }

    /// Closes the banner without hiding the version: "Later" after the release is installed.
    pub fn clear(&self) {
        self.state.set(UpdateState::idle());
    }

    /// Restarts the app so the freshly installed binary runs.
    pub fn restart(&self) {
        let store = *self;
        spawn_local(async move {
            if let Err(err) = tauri_ipc::restart_app().await {
                store.handle_failure(err, true);
            }
        });
    }

    /// Reports a rejected check or install: startup failures stay silent, and everything the
    /// user has to see goes to the message banner, which owns the localized wording.
    fn handle_failure(&self, error: String, manual: bool) {
        let message = update_failure_message(&error, &t_string!(self.i18n, common_error_msg));

        // Any failure replaces the announcement, so the banner must leave "available".
        self.state.set(UpdateState::idle());

        if !manual {
            leptos::logging::warn!("Automatic update check failed: {message}");
            return;
        }

        match classify_update_failure(&message) {
            UpdateFailure::Unavailable => {
                show_error(
                    t_string!(self.i18n, update_unavailable_msg).to_string(),
                    self.messages,
                );
            }
            UpdateFailure::NotFound => {
                show_info(
                    t_string!(self.i18n, update_not_found_msg).to_string(),
                    self.messages,
                );
            }
            UpdateFailure::Failed => {
                show_error(
                    t_display!(self.i18n, update_failed_msg, message = message).to_string(),
                    self.messages,
                );
            }
        }
    }
}
