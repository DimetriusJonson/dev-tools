import { basicSetup } from "codemirror";
import { EditorView, Decoration, placeholder } from "@codemirror/view";
import { EditorState, StateEffect, StateField, Compartment } from "@codemirror/state"
import { json } from "@codemirror/lang-json";
import { xml } from "@codemirror/lang-xml";
import { html } from "@codemirror/lang-html";
import { vsCodeDark } from '@fsegurai/codemirror-theme-vscode-dark'
import { vsCodeLight } from '@fsegurai/codemirror-theme-vscode-light'
import { search } from '@codemirror/search'

const themeCompartment = new Compartment();

const editorViews = new Set();

const setHighlightsEffect = StateEffect.define();

// Diff marks are decorations, so the compared text itself is never rewritten. A field is
// built per editor because a StateField instance can only be mounted once.
function createHighlightField() {
    return StateField.define({
        create: () => Decoration.none,
        update(decorations, transaction) {
            decorations = decorations.map(transaction.changes);

            for (const effect of transaction.effects) {
                if (effect.is(setHighlightsEffect)) {
                    const ranges = [];
                    const length = transaction.state.doc.length;

                    for (const highlight of effect.value) {
                        const from = Math.max(0, Math.min(highlight.from, length));
                        const to = Math.max(from, Math.min(highlight.to, length));

                        if (highlight.line) {
                            ranges.push(Decoration.line({ class: highlight.class })
                                .range(transaction.state.doc.lineAt(from).from));
                        } else if (to > from) {
                            ranges.push(Decoration.mark({ class: highlight.class }).range(from, to));
                        }
                    }

                    decorations = Decoration.set(ranges, true);
                }
            }

            return decorations;
        },
        provide: (field) => EditorView.decorations.from(field)
    });
}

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
        createHighlightField(),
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

window.initCodeEditor = (parentElement, initialValue, lang, readOnly, placeholderText, onDocChange) => {
    if (!parentElement) {
        return null;
    }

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

    // A view built while its container is still detached from the document cannot measure
    // anything, so measure again as soon as the browser has laid it out.
    if (!parentElement.isConnected) {
        requestAnimationFrame(() => editorView.requestMeasure());
    }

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

window.setCodeEditorHighlights = (editorView, highlightsJson) => {
    if (editorView) {
        editorView.dispatch({
            effects: setHighlightsEffect.of(JSON.parse(highlightsJson))
        });
    }
};

window.codeEditorChangeLang = (editorView, lang, readOnly, placeholderText, onDocChange) => {
    if (editorView) {
        let extensions = getBaseExtensions(onDocChange, readOnly, placeholderText);
        extensions.push(getExtensionsByLang(lang));

        editorView.dispatch({
            effects: StateEffect.reconfigure.of(extensions)
        });

    }
};


