use leptos::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// `element` is the container the editor is mounted into: the element is handed over
    /// instead of an id, because a freshly routed page is not yet reachable by lookup.
    #[wasm_bindgen(js_name = initCodeEditor)]
    pub fn init_code_editor(
        element: &JsValue,
        initial_val: &str,
        _lang: &str,
        read_only: bool,
        placeholder_text: &str,
        callback: &JsValue,
    ) -> JsValue;

    #[wasm_bindgen(js_name = setCodeEditorValue)]
    pub fn set_code_editor_value(editor_view: &JsValue, new_value: &str);

    /// Paints decoration ranges over the document without touching its text. `highlights` is
    /// a JSON array of `{from, to, line, class}`, with positions in UTF-16 code units.
    #[wasm_bindgen(js_name = setCodeEditorHighlights)]
    pub fn set_code_editor_highlights(editor_view: &JsValue, highlights: &str);

    #[wasm_bindgen(js_name = codeEditorChangeLang)]
    pub fn code_editor_change_lang(
        editor_view: &JsValue,
        lang: &str,
        read_only: bool,
        placeholder_text: &str,
        callback: &JsValue,
    );
}
