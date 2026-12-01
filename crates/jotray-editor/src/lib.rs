//! # Jotray Editor
//!
//! Text editing engine for Jotray - handles all editing operations.
//!
//! ## Architecture
//!
//! - `editor.rs` - Core editor interface and state
//! - `operations.rs` - Edit operations (insert, delete, format)
//! - `undo.rs` - Undo/redo stack management
//! - `selection.rs` - Text selection and cursor management

pub mod editor;
pub mod operations;
pub mod selection;
pub mod undo;

pub use editor::Editor;
pub use operations::EditOperation;
pub use selection::Selection;
pub use undo::UndoStack;
