import { basicSetup } from "codemirror";
import { EditorView, placeholder } from "@codemirror/view";
import { EditorState, StateEffect, Compartment } from "@codemirror/state"
import { json } from "@codemirror/lang-json";
import { xml } from "@codemirror/lang-xml";
import { html } from "@codemirror/lang-html";
import { vsCodeDark } from '@fsegurai/codemirror-theme-vscode-dark'
import { vsCodeLight } from '@fsegurai/codemirror-theme-vscode-light'
import { search } from '@codemirror/search'

const themeCompartment = new Compartment();

const editorViews = new Set();

// The theme switch mirrors the resolved theme into the `dark` class of <html>.
function getSystemTheme() {
    return document.documentElement.classList.contains('dark') ? vsCodeDark : vsCodeLight;
}

function refreshEditorsTheme() {
    for (const editorView of editorViews) {
        try {
            editorView.dispatch({ effects: themeCompartment.reconfigure(getSystemTheme()) });
        } catch {
            editorViews.delete(editorView);
        }
    }
}

new MutationObserver(refreshEditorsTheme).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['class', 'data-theme']
});

function getBaseExtensions(onDocChange, readOnly, placeholderText) {
    let extensions = [
        placeholder(placeholderText),
        basicSetup,
        EditorView.lineWrapping,
        EditorState.readOnly.of(readOnly),
        themeCompartment.of(getSystemTheme()),
        search({
            scrollToMatch: (range) => EditorView.scrollIntoView(range, { y: "start" })
        }),
        EditorView.updateListener.of((update) => {
            if (update.docChanged) {
                onDocChange(update.state.doc.toString());
            }
        })
    ];

    return extensions;
}

function getExtensionsByLang(lang) {
    let extensions = [];
    if (lang == "xml") {
        extensions.push(xml());
    } else if (lang == "json") {
        extensions.push(json());
    } else if (lang == "html") {
        extensions.push(html());
    }

    return extensions;
}

window.initCodeEditor = (elementId, initialValue, lang, readOnly, placeholderText, onDocChange) => {
    const parentElement = document.getElementById(elementId);

    let extensions = getBaseExtensions(onDocChange, readOnly, placeholderText);
    extensions.push(getExtensionsByLang(lang));

    let startState = EditorState.create({
        doc: initialValue,
        extensions: extensions
    })

    const editorView = new EditorView({
        state: startState,
        parent: parentElement
    });
    editorViews.add(editorView);

    return editorView;
};

window.setCodeEditorValue = (editorView, newValue) => {
    if (editorView) {
        editorView.dispatch({
            changes: {
                from: 0,
                to: editorView.state.doc.length,
                insert: newValue
            }
        });
    }
};

// RECONFIGURE

window.codeEditorChangeLang = (editorView, lang, readOnly, onDocChange) => {
    if (editorView) {
        let extensions = getBaseExtensions(onDocChange, readOnly);
        extensions.push(getExtensionsByLang(lang));

        editorView.dispatch({
            effects: StateEffect.reconfigure.of(extensions)
        });

    }
};


