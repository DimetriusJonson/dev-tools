//! A native code editor: a transparent textarea over a painted overlay, with syntax
//! highlighting, a line gutter, diff marks and in-editor search.
//!
//! The public surface is [`CodeEditor`] (same props contract as the old CodeMirror
//! component) and [`EditorHighlight`], the ranges a caller paints over the text. Folding
//! (`xml`/`html`/`json`) collapses matched regions into a marker line. The
//! inner modules are pure and unit-tested off-wasm: `model` (text + line index),
//! `highlights` (decoration splitting), `search` (match finding), `syntax` (lexers),
//! `fold` (regions + view projection) and `render` (overlay HTML). `controller` glues
//! them to the DOM.

mod component;
mod controller;
mod fold;
mod highlights;
mod model;
mod render;
mod search;
mod syntax;
mod view_window;

pub use component::{CodeEditor, WrapToggle};
pub use controller::{READ_ONLY_PLAIN_BYTE_THRESHOLD, READ_ONLY_PLAIN_LINE_THRESHOLD};
pub use highlights::EditorHighlight;
