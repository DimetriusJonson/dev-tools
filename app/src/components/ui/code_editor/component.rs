//! The native editor: a transparent textarea over a painted overlay.
//!
//! The textarea owns the caret, the selection and the scrolling; the overlay underneath
//! paints the tokens, the gutter and the diff/search decorations. Every change funnels
//! through [`EditorController::render`], which rebuilds the overlay HTML in one pass.

use leptos::html::{Div, Input, Textarea};
use leptos::prelude::*;
use std::sync::{Arc, Mutex};
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::JsValue;
use web_sys::wasm_bindgen::prelude::Closure;
use web_sys::{ClipboardEvent, Element, FocusEvent, KeyboardEvent, MouseEvent};

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::components::ui::icon_button::{IconButton, IconButtonColor};
use crate::i18n::*;

use super::controller::{EditorController, EditorState};
use super::fold;
use super::highlights::EditorHighlight;

/// Carries non-`Send` wasm handles (closures, observers) into `on_cleanup`.
/// On `wasm32-unknown-unknown` everything runs on a single thread and the
/// cleanup runs on the thread that created the owner, so the auto traits hold.
#[repr(transparent)]
struct SingleThread<T>(T);
unsafe impl<T> Send for SingleThread<T> {}
unsafe impl<T> Sync for SingleThread<T> {}

#[component]
pub fn CodeEditor(
    element_id: String,
    #[prop(optional)] class_name: String,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    lang: ReadSignal<String>,
    #[prop(optional)] hidden: Option<Box<dyn Fn() -> bool + Send + Sync + 'static>>,
    #[prop(optional)] read_only: bool,
    /// Raises the plain-mode degradation threshold `(lines, bytes)` above its default for
    /// editable editors. For content that arrives from a read-only editor (the Share
    /// page) where the overlay paint is windowed, so the per-keystroke funnel no longer
    /// scales with the document size.
    #[prop(optional)]
    plain_limit: Option<(usize, usize)>,
    #[prop(optional)] placeholder: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
    /// Marks painted over the document (the compare page's diff decoration). The caller
    /// owns their lifecycle: an edit is its own signal to clear them.
    #[prop(optional)]
    highlights: Option<ReadSignal<Vec<EditorHighlight>>>,
    /// Kept for the old JS editor's contract: the native editor exists from the first
    /// render, so there is nothing to initialise.
    #[prop(optional)]
    init_on_mount: bool,
    /// The wrap mode lives in the panel header: the caller owns the signal and flips it
    /// with a [`WrapToggle`] button. The stored flag restores the mode on the next
    /// mount, per editor. Without the prop the editor carries no toggle and stays
    /// unwrapped (the compare page).
    #[prop(optional)]
    wrap: Option<RwSignal<bool>>,
) -> impl IntoView {
    let _ = init_on_mount;
    let i18n = use_i18n();

    let root_ref = NodeRef::<Div>::new();
    let lines_ref = NodeRef::<Div>::new();
    let textarea_ref = NodeRef::<Textarea>::new();
    let fold_layer_ref = NodeRef::<Div>::new();
    let search_input_ref = NodeRef::<Input>::new();

    let state = Arc::new(Mutex::new(EditorState::new(
        &value.get_untracked(),
        &lang.get_untracked(),
        read_only,
    )));
    if let Some(limits) = plain_limit {
        state.lock().unwrap().plain_limits = limits;
    }
    let controller =
        EditorController::new(state.clone(), lines_ref, textarea_ref, root_ref, fold_layer_ref);

    let (search_open, set_search_open) = signal(false);
    // An external `value` that arrived while the IME was composing: it is held aside and
    // applied when the composition ends, since a commit from the textarea would
    // otherwise overwrite it with the in-flight composition.
    let pending_value: RwSignal<Option<String>> = RwSignal::new(None);
    // `(active, total)` of the search, `(0, 0)` when nothing matches.
    let (search_count, set_search_count) = signal((0usize, 0usize));

    // Wrap mode: the header's toggle flips the controller's wrap mode and the stored
    // flag restores it on the next mount, per editor. The mode reaches the DOM through
    // an effect that tracks the root: its first run before the mount parks the mode in
    // the state, and the re-run once the root exists carries the class and the repaint.
    if let Some(wrap) = wrap {
        let wrap_key = format!("code_editor_wrap_{element_id}");
        {
            let controller = controller.clone();
            Effect::new(move || {
                if root_ref.get().is_some() {
                    controller.set_wrap(wrap.get());
                }
            });
        }
        {
            let controller = controller.clone();
            let wrap_key = wrap_key.clone();
            Effect::watch(
                move || wrap.get(),
                move |on, _, _| {
                    // The same guard as the root-tracking effect above: a wrap change
                    // landing before the mount must not park the mode in the state —
                    // `set_wrap` would early-return on the re-run and the `ce-wrap` class
                    // would never land. The stored preference stands either way.
                    if root_ref.get_untracked().is_some() {
                        controller.set_wrap(*on);
                    }
                    set_local_store_value(&wrap_key, if *on { "1" } else { "0" });
                },
                false,
            );
        }
        if get_local_store_value(&wrap_key, "0".to_owned()) == "1" {
            wrap.set(true);
        }
    }

    let placeholder_memo = Memo::new(move |_| match &placeholder {
        Some(placeholder) => placeholder(),
        None => String::new(),
    });

    // The whole edit funnel: read the textarea, map the edited view back to the document,
    // refresh the model, echo to the signal and repaint. `set_text` is a no-op when the
    // text did not change, so the `compositionend` and the `input` that follows it cannot
    // double-apply.
    let commit = {
        let controller = controller.clone();
        let state = state.clone();
        UnsyncCallback::new(move |()| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let view = textarea.value();

            // The textarea holds the view: with collapsed folds its value carries the
            // marker lines, spliced back into the document here. An edit that broke the
            // marker structure cannot be mapped back: taking the view as-is would drop
            // the hidden lines and leak the markers into the document, so the edit is
            // rejected and the model stands.
            let doc = {
                let state = state.lock().unwrap();
                if fold::any_collapsed(&state.folds) {
                    match fold::expand(&state.model, &state.folds, &view) {
                        Some(doc) => doc,
                        None => state.model.text().to_owned(),
                    }
                } else {
                    view
                }
            };

            controller.set_text(&doc);
            // A rejected edit left the model untouched, so `set_text` did nothing and the
            // textarea still holds the broken view: repaint it from the model. Setting the
            // value programmatically drops the selection to the end and reflows the scroll
            // range, so the caret and the scroll are put back (clamped to the projected
            // view) — the same restore a fold toggle does — or the rejected edit throws
            // the caret across the document and the next keystroke lands far from it.
            if let Some(textarea) = textarea_ref.get_untracked() {
                let projected = {
                    let state = state.lock().unwrap();
                    fold::project(&state.model, &state.folds)
                        .unwrap_or_else(|| state.model.text().to_owned())
                };
                if textarea.value() != projected {
                    let sel = (
                        textarea.selection_start().ok().flatten().map(|v| v as usize),
                        textarea.selection_end().ok().flatten().map(|v| v as usize),
                    );
                    let scroll_top = textarea.scroll_top();
                    let _ = textarea.set_value(&projected);
                    let limit = projected.encode_utf16().count();
                    if let (Some(from), Some(to)) = (sel.0, sel.1) {
                        let (from, to) = fold::clamp_selection(from, to, limit);
                        let _ = textarea.set_selection_start(Some(from as u32));
                        let _ = textarea.set_selection_end(Some(to as u32));
                    }
                    let max_top = textarea.scroll_height().max(textarea.client_height())
                        - textarea.client_height();
                    textarea.set_scroll_top(scroll_top.clamp(0, max_top));
                }
            }
            set_value.set(doc);

            let query = state.lock().unwrap().query.clone();
            if !query.is_empty() {
                controller.run_search(&query);
                set_search_count.set(controller.search_stats());
            }
            controller.render();
        })
    };

    let on_input = {
        let state = state.clone();
        move |_ev| {
            // Mid-composition the textarea value is not yet the final text; applying it
            // would reset the IME. The final text lands with `compositionend`.
            if state.lock().unwrap().composing {
                return;
            }
            commit.run(());
        }
    };

    let on_scroll = {
        let controller = controller.clone();
        // The windowed paint repaints the overlay only when the row window moved; a
        // scroll inside the painted window is a pure scroll sync of the layers.
        move |_ev| controller.paint_window()
    };

    // The selection repaint: the textarea's native `::selection` highlight is
    // suppressed, so the overlay paints the tint of the covered rows itself — a
    // collapsed fold's marker row is one character in the textarea while the overlay
    // paints it wide (start line, ellipsis, closing tag). The controller tints the
    // covered rows and repaints only when the covered marker rows or the focus moved.
    // `select` reports the selections; `mouseup` and `keyup` catch the caret moves
    // (a click deselecting a covered row) some browsers miss on `select`. The
    // document-level `selectionchange` below is what keeps the tint live during a
    // drag — `select` only lands once the selection settles (mouseup) in Chromium and
    // WebKit, so without it the tint appears when the button releases, late. `focus`
    // and `blur` follow the focus: the tint goes with it (out of focus the native
    // highlight is gone), and neither event fires a `selectionchange`.
    let on_select = {
        let controller = controller.clone();
        move |_ev: web_sys::Event| controller.paint_selection()
    };
    let on_focus = {
        let controller = controller.clone();
        move |_ev: FocusEvent| controller.paint_selection()
    };
    let on_blur = {
        let controller = controller.clone();
        move |_ev: FocusEvent| controller.paint_selection()
    };
    let on_mouseup = {
        let controller = controller.clone();
        move |_ev: MouseEvent| controller.paint_selection()
    };
    let on_keyup = {
        let controller = controller.clone();
        move |_ev: KeyboardEvent| controller.paint_selection()
    };

    let open_search = {
        UnsyncCallback::new(move |_| {
            set_search_open.set(true);
        })
    };

    // The search panel is mounted by a `<Show>`, so the input does not exist when
    // `open_search` runs: focus it once the panel is up (the immediate lookup in
    // `open_search` would find nothing on the first open).
    Effect::new(move || {
        if search_open.get() {
            if let Some(input) = search_input_ref.get() {
                let _ = input.focus();
            }
        }
    });

    let close_search = {
        let controller = controller.clone();
        UnsyncCallback::new(move |_| {
            // Nothing to close: skipping keeps a stray Escape on the textarea from
            // clearing the query and re-rendering for nothing.
            if !search_open.get() {
                return;
            }
            set_search_open.set(false);
            controller.run_search("");
            set_search_count.set((0, 0));
            controller.render();
            if let Some(textarea) = textarea_ref.get_untracked() {
                let _ = textarea.focus();
            }
        })
    };

    let navigate = {
        let controller = controller.clone();
        UnsyncCallback::new(move |delta: isize| {
            controller.goto_match(delta);
            set_search_count.set(controller.search_stats());
        })
    };

    // Navigation started from the search panel (Enter, F3 or the ‹/› buttons): the
    // focus must stay in the search field, so the next keystrokes keep typing the
    // query instead of editing the document over the selected match.
    let navigate_from_search = {
        let navigate = navigate.clone();
        UnsyncCallback::new(move |delta: isize| {
            navigate.run(delta);
            if let Some(input) = search_input_ref.get_untracked() {
                let _ = input.focus();
            }
        })
    };

    let on_search_input = {
        let controller = controller.clone();
        UnsyncCallback::new(move |()| {
            let Some(input) = search_input_ref.get_untracked() else { return };
            controller.run_search(&input.value());
            set_search_count.set(controller.search_stats());
            controller.render();
        })
    };

    let on_keydown = {
        let navigate = navigate.clone();
        let close_search = close_search.clone();
        let state = state.clone();
        let controller = controller.clone();
        move |ev: KeyboardEvent| {
            // Ctrl on Linux/Windows, Cmd on macOS: without the meta check the browser
            // would open its own find bar on macOS instead of the editor's. The shortcut
            // matches `code`, the physical key, not `key`, the character: with a Cyrillic
            // layout Ctrl+F arrives as «ф» and a character match would never fire — the
            // same for whatever letter any other layout puts on that key.
            if (ev.ctrl_key() || ev.meta_key()) && ev.code() == "KeyF" {
                ev.prevent_default();
                open_search.run(());
            } else if (ev.ctrl_key() || ev.meta_key()) && ev.code() == "KeyZ" {
                // The editor keeps its own undo history: the textarea's native undo dies
                // on every programmatic re-projection of its value (a fold toggle, a cut,
                // an external change rewrites the value and the browser drops the stack),
                // so Ctrl+Z steps the controller's stacks instead. Same keying as Ctrl+F.
                let composing = state.lock().unwrap().composing;
                if read_only || composing {
                    return; // a readonly surface takes no edit; mid-composition the IME stands
                }
                ev.prevent_default();
                if ev.shift_key() {
                    controller.redo();
                } else {
                    controller.undo();
                }
                // The stepped text echoes to the value signal and the search count, as a
                // commit's do: the stacks carry texts only, and the model holds the rest.
                set_value.set(state.lock().unwrap().model.text().to_owned());
                set_search_count.set(controller.search_stats());
            } else if (ev.ctrl_key() || ev.meta_key()) && ev.code() == "KeyY" {
                // Windows' redo shortcut; Shift+Ctrl+Z above covers the rest.
                let composing = state.lock().unwrap().composing;
                if read_only || composing {
                    return;
                }
                ev.prevent_default();
                controller.redo();
                set_value.set(state.lock().unwrap().model.text().to_owned());
                set_search_count.set(controller.search_stats());
            } else if ev.key().as_str() == "Tab" && ev.shift_key() {
                // Shift+Tab inserts a tab character instead of walking the focus
                // backwards: the editor is a text surface and owes its user the tab key.
                // The replacement is mapped through the fold plan, so a selection across a
                // marker replaces the fold's source lines instead of breaking the view. The
                // caret lands after the tab, and the synthetic `input` runs the commit funnel.
                if read_only || state.lock().unwrap().composing {
                    return; // a readonly surface takes no edit; mid-composition the IME stands
                }
                ev.prevent_default();
                let Some(textarea) = textarea_ref.get_untracked() else { return };
                let units = textarea.value().encode_utf16().count();
                let at = |off: Option<u32>| off.map(|v| (v as usize).min(units)).unwrap_or(units);
                let (from, to) = (
                    at(textarea.selection_start().ok().flatten()),
                    at(textarea.selection_end().ok().flatten()),
                );
                let (from, to) = (from.min(to), from.max(to));
                let (next, caret_doc) = {
                    let state = state.lock().unwrap();
                    fold::replace_view_range_doc(&state.model, &state.folds, from, to, "\t")
                };
                let scroll_top = textarea.scroll_top();
                controller.set_text(&next);
                let caret = {
                    let state = state.lock().unwrap();
                    let caret = fold::doc_to_view(&state.model, &state.folds, caret_doc);
                    let projected = fold::project(&state.model, &state.folds)
                        .unwrap_or_else(|| state.model.text().to_owned());
                    caret.min(projected.encode_utf16().count()) as u32
                };
                let _ = textarea.set_selection_start(Some(caret));
                let _ = textarea.set_selection_end(Some(caret));
                let max_top = textarea.scroll_height().max(textarea.client_height())
                    - textarea.client_height();
                textarea.set_scroll_top(scroll_top.clamp(0, max_top));
                if let Ok(input) = web_sys::Event::new("input") {
                    let _ = textarea.dispatch_event(&input);
                }
            } else if ev.key().as_str() == "F3" {
                ev.prevent_default();
                navigate.run(if ev.shift_key() { -1 } else { 1 });
            } else if ev.key().as_str() == "Escape" {
                // `close_search` ignores the press when the panel is closed.
                close_search.run(());
            }
        }
    };

    let on_search_keydown = {
        let navigate = navigate_from_search.clone();
        let close_search = close_search.clone();
        UnsyncCallback::new(move |ev: KeyboardEvent| {
            if ev.key().as_str() == "Enter" || ev.key().as_str() == "F3" {
                ev.prevent_default();
                navigate.run(if ev.shift_key() { -1 } else { 1 });
            } else if ev.key().as_str() == "Escape" {
                ev.prevent_default();
                close_search.run(());
            }
        })
    };

    // The mousedown default — the browser focusing the button — is cancelled: the
    // textarea would blur, the blur repaints the selection, the repaint rebuilds the
    // fold layer, and the button under the cursor is replaced between mousedown and
    // mouseup — the click never lands and the fold would toggle on the *second*
    // click. The textarea keeps focus, the click lands where it pressed.
    let on_fold_mousedown = { move |ev: MouseEvent| ev.prevent_default() };

    // The fold buttons are painted by the controller, so their clicks are delegated:
    // the layer holds nothing but `button.ce-fold-btn`, each carrying its fold's start
    // line in `data-start`.
    let on_fold_click = {
        let controller = controller.clone();
        move |ev: MouseEvent| {
            let Some(target) = ev.target() else { return };
            let Some(element) = target.dyn_ref::<Element>() else { return };
            let Some(button) = element.closest("button.ce-fold-btn").ok().flatten() else {
                return;
            };
            let Some(start) =
                button.get_attribute("data-start").and_then(|start| start.parse::<usize>().ok())
            else {
                return;
            };
            ev.stop_propagation();
            controller.toggle_fold(start);
            // The click leaves the focus on the button (a following Space/Enter would
            // re-toggle the fold instead of typing): hand the focus back to the
            // textarea, where the user's next keystroke belongs.
            if let Some(textarea) = textarea_ref.get_untracked() {
                // `prevent_scroll`: the caret keeps its document position, which may be far
                // from the viewport the user scrolled to before clicking the button — a
                // plain focus would drag the view down to the caret.
                let options = web_sys::FocusOptions::new();
                options.set_prevent_scroll(true);
                let _ = textarea.focus_with_options(&options);
            }
        }
    };

    // The textarea's value is the collapsed view: a copy or cut taken from it would
    // carry the marker lines and drop the hidden lines. On a successful clipboard write,
    // both handlers use the source text of the selection and cancel the default — even
    // with nothing collapsed, where the view is the document: the browser's own
    // serialization must not reach the clipboard either, since a visual wrap could make
    // it carry soft-wrap breaks. A failed cut write cancels the native cut without
    // deleting the selection.
    let on_copy = {
        let state = state.clone();
        move |ev: ClipboardEvent| {
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            if state.lock().unwrap().composing {
                return; // the browser should copy the in-flight composition as-is
            }
            let (Some(start), Some(end)) = (
                textarea.selection_start().ok().flatten(),
                textarea.selection_end().ok().flatten(),
            ) else {
                return;
            };
            if start == end {
                return; // no selection: a copy must not clear the clipboard
            }
            let doc = {
                let state = state.lock().unwrap();
                fold::selection_text(&state.model, &state.folds, start as usize, end as usize)
            };
            if let Some(data) = ev.clipboard_data() {
                if data.set_data("text/plain", &doc).is_err() {
                    return; // leave the browser's default copy intact if writing failed
                }
                ev.prevent_default();
            }
        }
    };

    // A cut also removes the selection: the default is cancelled, so the selection is
    // removed from the *document* here and the `input` event runs the same commit funnel a
    // keystroke goes through (value signal, search and repaint stay in sync). Splicing the
    // view instead — what a plain `remove_view_range` does — breaks a cut whose selection
    // touches a marker line: the marker character leaves the view but the fold's hidden
    // lines were never in it, so `expand` rejects the broken structure and the whole cut
    // reverts while the clipboard already carries its text.
    let on_cut = {
        let state = state.clone();
        let controller = controller.clone();
        move |ev: ClipboardEvent| {
            if read_only || state.lock().unwrap().composing {
                return; // a readonly surface takes no edit; mid-composition the IME stands
            }
            let Some(textarea) = textarea_ref.get_untracked() else { return };
            let (Some(start), Some(end)) = (
                textarea.selection_start().ok().flatten(),
                textarea.selection_end().ok().flatten(),
            ) else {
                return;
            };
            if start == end {
                return;
            }
            let (doc, next) = {
                let state = state.lock().unwrap();
                (
                    fold::selection_text(&state.model, &state.folds, start as usize, end as usize),
                    fold::remove_view_range_doc(
                        &state.model,
                        &state.folds,
                        start as usize,
                        end as usize,
                    ),
                )
            };
            let Some(data) = ev.clipboard_data() else {
                // The native cut would delete the selection even without a clipboard write.
                ev.prevent_default();
                return;
            };
            if data.set_data("text/plain", &doc).is_err() {
                // Cancel the native cut too: otherwise its default action deletes the
                // selection even though the clipboard write failed.
                ev.prevent_default();
                return;
            }
            ev.prevent_default();
            // The caret lands where a native cut puts it — at the start of the removed
            // range: the document offset the selection start pointed at, carried onto the
            // new view (the folds are recomputed for the shortened document). `set_text`
            // rewrites the textarea's value, which drops the selection to the end and
            // reflows the scroll range, so the caret and the scroll are put back the way
            // a fold toggle does — otherwise the cut throws the caret across the document.
            let caret_at = {
                let state = state.lock().unwrap();
                fold::view_to_doc(&state.model, &state.folds, start.min(end) as usize)
            };
            let scroll_top = textarea.scroll_top();
            controller.set_text(&next);
            let caret = {
                let state = state.lock().unwrap();
                let caret = fold::doc_to_view(&state.model, &state.folds, caret_at);
                let projected = fold::project(&state.model, &state.folds)
                    .unwrap_or_else(|| state.model.text().to_owned());
                caret.min(projected.encode_utf16().count()) as u32
            };
            let _ = textarea.set_selection_start(Some(caret));
            let _ = textarea.set_selection_end(Some(caret));
            let max_top =
                textarea.scroll_height().max(textarea.client_height()) - textarea.client_height();
            textarea.set_scroll_top(scroll_top.clamp(0, max_top));
            if let Ok(input) = web_sys::Event::new("input") {
                let _ = textarea.dispatch_event(&input);
            }
        }
    };

    // Mount plus every external change of `value`: the echo of our own `set_value` is
    // skipped (the model already holds it), everything else is pushed into the editor.
    // The first run paints the overlay: the model starts equal to the value, but the
    // DOM nodes only exist after the mount.
    {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            if textarea_ref.get().is_none() {
                return;
            }
            let next = value.get();
            if state.lock().unwrap().composing {
                // Mid-composition the textarea holds the in-flight composition: pushing
                // the external value in would reset the IME. Hold it and apply it when
                // the composition ends, instead of dropping it on the floor.
                pending_value.set(Some(next));
                return;
            }
            if next == state.lock().unwrap().model.text() {
                // The editor may mount with the value signal already seeded (the Share
                // page fills its editor before navigating here): the textarea starts
                // empty, so project the model into it before the first paint, or the
                // placeholder would show through and the first commit would wipe the
                // document.
                if let Some(textarea) = textarea_ref.get_untracked() {
                    let view = {
                        let state = state.lock().unwrap();
                        fold::project(&state.model, &state.folds)
                            .unwrap_or_else(|| state.model.text().to_owned())
                    };
                    if textarea.value() != view {
                        let _ = textarea.set_value(&view);
                    }
                }
                if !state.lock().unwrap().painted {
                    controller.render();
                }
                return;
            }
            // `set_text` re-projects the textarea onto the view of the new text (the
            // collapsed one while folds are folded), so the raw document is not written
            // into the textarea here: that would flash the hidden lines and reset the
            // caret once more.
            controller.set_text(&next);

            let query = state.lock().unwrap().query.clone();
            if !query.is_empty() {
                controller.run_search(&query);
                set_search_count.set(controller.search_stats());
            }
            controller.render();
        });
    }

    // A language switch recomputes the folds (a different language folds differently):
    // everything unfolds, and the textarea value is re-projected from the new view.
    {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            let lang = lang.get();
            let mut state = state.lock().unwrap();
            if lang == state.lang {
                return;
            }
            state.set_lang(&lang);
            let desired = fold::project(&state.model, &state.folds)
                .unwrap_or_else(|| state.model.text().to_owned());
            if let Some(textarea) = textarea_ref.get_untracked() {
                if textarea.value() != desired {
                    let _ = textarea.set_value(&desired);
                }
            }
            drop(state);
            controller.render();
        });
    }

    // The fold-button labels follow the UI locale; the buttons are painted by the
    // controller, so the effect repaints the layer after a locale switch.
    {
        let state = state.clone();
        let controller = controller.clone();
        let i18n = i18n.clone();
        Effect::new(move || {
            let _ = i18n.get_locale(); // tracked: re-run on every locale switch
            let labels = (
                t_string!(i18n, code_editor_fold_btn).to_owned(),
                t_string!(i18n, code_editor_unfold_btn).to_owned(),
            );
            let mut state = state.lock().unwrap();
            if state.fold_labels == labels {
                return;
            }
            state.fold_labels = labels;
            drop(state);
            controller.render();
        });
    }

    if let Some(highlights) = highlights {
        let state = state.clone();
        let controller = controller.clone();
        Effect::new(move || {
            let highlights = highlights.get();
            state.lock().unwrap().highlights = highlights;
            controller.render();
        });
    }

    // `hidden` is shared: the class binding toggles the root, and the effect below
    // re-applies the overlay geometry when it flips back to visible.
    let hidden: Option<Arc<dyn Fn() -> bool + Send + Sync>> = hidden.map(Arc::from);

    // Coming back from hidden: a hidden root has no box, so the geometry recorded
    // while hidden is stale — re-apply it once the root is visible again.
    if let Some(hidden) = hidden.clone() {
        let controller = controller.clone();
        Effect::new(move || {
            if !hidden() {
                controller.relayout();
            }
        });
    }

    // Geometry follows the container: a `ResizeObserver` on the root re-applies the
    // overlay geometry when the editor's box changes (a panel drag, a tab switch, a
    // window resize — including the first notification `observe` sends). Without
    // `ResizeObserver` (an old WebKit) the window's `resize` event stands in. Both
    // are released through `on_cleanup`, so nothing outlives the editor.
    {
        let controller = controller.clone();
        let installed = Arc::new(Mutex::new(false));
        Effect::new(move || {
            if *installed.lock().unwrap() {
                return;
            }
            let Some(root) = root_ref.get() else { return };
            let Some(window) = web_sys::window() else { return };
            let has_resize_observer =
                js_sys::Reflect::has(&window.clone().into(), &"ResizeObserver".into())
                    .unwrap_or(false);
            *installed.lock().unwrap() = true;
            if has_resize_observer {
                let cb: Closure<dyn Fn(JsValue, web_sys::ResizeObserver)> = {
                    let controller = controller.clone();
                    Closure::new(move |_, _| controller.relayout())
                };
                let Ok(observer) = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()) else {
                    return;
                };
                let Some(root_el) = root.dyn_ref::<Element>() else { return };
                observer.observe(root_el);
                let held = SingleThread((observer, cb));
                on_cleanup(move || {
                    // Bind the whole wrapper first: a precise capture would take the
                    // closure out of it, and the cleanup must stay `Send + Sync`.
                    let held = held;
                    // Disconnect before the drop: an observer that is still observing
                    // keeps its JS-side callback table entry alive until the GC.
                    held.0.0.disconnect();
                });
            } else {
                let on_resize = controller.clone();
                let cb: Closure<dyn Fn()> = Closure::new(move || on_resize.relayout());
                if window
                    .add_event_listener_with_callback("resize", cb.as_ref().unchecked_ref())
                    .is_err()
                {
                    return;
                }
                let held = SingleThread((window, cb));
                on_cleanup(move || {
                    let held = held;
                    let (window, cb) = held.0;
                    let _ = window
                        .remove_event_listener_with_callback("resize", cb.as_ref().unchecked_ref());
                });
            }
        });
    }

    // The drag-time selection repaint: the document's `selectionchange` fires on every
    // selection step — including mid-drag, where the textarea's `select` event stands
    // silent until the button releases — so the covered-row tint follows the pointer.
    // The repaint stands down cheaply when the selection did not move the covered rows,
    // and selections made outside this editor leave its own range untouched. Installed
    // once (the effect reads nothing reactive) and released through `on_cleanup`.
    {
        let controller = controller.clone();
        Effect::new(move || {
            let Some(document) = web_sys::window().and_then(|window| window.document()) else {
                return;
            };
            let cb: Closure<dyn Fn()> = {
                let controller = controller.clone();
                Closure::new(move || controller.paint_selection())
            };
            if document
                .add_event_listener_with_callback("selectionchange", cb.as_ref().unchecked_ref())
                .is_err()
            {
                return;
            }
            let held = SingleThread((document, cb));
            on_cleanup(move || {
                let held = held;
                let (document, cb) = held.0;
                let _ = document.remove_event_listener_with_callback(
                    "selectionchange",
                    cb.as_ref().unchecked_ref(),
                );
            });
        });
    }

    view! {
        <div id={element_id} node_ref=root_ref
            class={format!("ce-root w-full bg-surface {}", class_name)}
            class:hidden={move || hidden.as_ref().map(|v| v()).unwrap_or_default()}
        >
            <div class="ce-lines" node_ref=lines_ref></div>

            <div
                class="ce-fold-layer"
                node_ref=fold_layer_ref
                on:click=on_fold_click
                on:mousedown=on_fold_mousedown
            ></div>

            <textarea
                class="ce-textarea"
                node_ref=textarea_ref
                wrap="off"
                readonly={read_only}
                placeholder={move || placeholder_memo.get()}
                on:input=on_input
                on:compositionstart={
                    let state = state.clone();
                    let root_ref = root_ref;
                    move |_ev| {
                        state.lock().unwrap().composing = true;
                        // The overlay still shows the pre-composition document while the
                        // textarea holds the in-flight composition: paint the raw text
                        // instead, or the IME preview would be invisible (transparent
                        // textarea over a stale overlay).
                        if let Some(root) = root_ref.get_untracked() {
                            let _ = root.class_list().add_1("ce-composing");
                        }
                    }
                }
                on:compositionend={
                    let state = state.clone();
                    let controller = controller.clone();
                    let commit = commit.clone();
                    let pending_value = pending_value;
                    let root_ref = root_ref;
                    move |_ev| {
                        state.lock().unwrap().composing = false;
                        if let Some(root) = root_ref.get_untracked() {
                            let _ = root.class_list().remove_1("ce-composing");
                        }
                        // An external value that arrived mid-composition wins over the
                        // composition the textarea would otherwise re-apply on top. It
                        // goes through the model rather than into the textarea as-is: with
                        // collapsed folds the document has no marker lines, and the commit
                        // funnel would reject that as a broken edit.
                        if let Some(external) = pending_value.write().take() {
                            controller.set_text(&external);
                            set_value.set(external);
                        }
                        commit.run(());
                    }
                }
                on:scroll=on_scroll
                on:select=on_select
                on:focus=on_focus
                on:blur=on_blur
                on:mouseup=on_mouseup
                on:keyup=on_keyup
                on:copy=on_copy
                on:cut=on_cut
                on:keydown=on_keydown
            />

            <Show when=move || search_open.get()>
                <div class="ce-search">
                    <input
                        class="ce-search-input"
                        node_ref=search_input_ref
                        type="text"
                        placeholder=move || t_string!(i18n, code_editor_search_placeholder).to_owned()
                        on:input=move |_ev| on_search_input.run(())
                        on:keydown=move |ev| on_search_keydown.run(ev)
                    />
                    <span class="ce-search-count">
                        {move || match search_count.get() {
                            (0, 0) => String::new(),
                            (active, total) => format!("{active}/{total}"),
                        }}
                    </span>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_prev).to_owned()
                        title=move || t_string!(i18n, code_editor_search_prev).to_owned()
                        on:click=move |_| navigate_from_search.run(-1)
                    >"‹"</button>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_next).to_owned()
                        title=move || t_string!(i18n, code_editor_search_next).to_owned()
                        on:click=move |_| navigate_from_search.run(1)
                    >"›"</button>
                    <button type="button" class="ce-search-btn"
                        aria-label=move || t_string!(i18n, code_editor_search_close).to_owned()
                        title=move || t_string!(i18n, code_editor_search_close).to_owned()
                        on:click=move |_| close_search.run(())
                    >"×"</button>
                </div>
            </Show>
        </div>
    }
}

/// The panel-header toggle of the editor's wrap mode: the caller owns the signal
/// ([`CodeEditor`] persists it per editor) and this button flips it. The accent tint
/// marks the on state, `aria-pressed` reports it.
#[component]
pub fn WrapToggle(wrap: RwSignal<bool>) -> impl IntoView {
    let i18n = use_i18n();
    view! {
        <IconButton
            label=move || t_string!(i18n, code_editor_wrap_label).to_owned()
            color=Signal::derive(move || {
                if wrap.get() { IconButtonColor::Accent } else { IconButtonColor::Plain }
            })
            pressed=Signal::derive(move || wrap.get())
            on_click=Callback::new(move |_| wrap.update(|w| *w = !*w))
        >
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
            >
                <path d="M3 6h18"></path>
                <path d="M3 12h15a3 3 0 1 1 0 6h-4"></path>
                <polyline points="16 15 13 18 16 21"></polyline>
            </svg>
        </IconButton>
    }
}
