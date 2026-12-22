//! # Wisp Editor
//!
//! Text editing engine for Wisp - handles all editing operations.
//!
//! ## Architecture
//!
//! - `editor.rs` - Core editor interface and state
//! - `operations.rs` - Edit operations (insert, delete, format)
//! - `undo.rs` - Undo/redo stack management
//! - `selection.rs` - Text selection and cursor management
//! - `transaction.rs` - Atomic character-offset edit batches

pub mod diff;
pub mod editor;
pub mod operations;
pub mod selection;
pub mod transaction;
pub mod undo;
mod word;

pub use editor::{Editor, IndentRules};
pub use operations::EditOperation;
pub use selection::Selection;
pub use transaction::{CharSelection, EditBatch, EditError, TextEdit};
pub use undo::{UndoStack, DEFAULT_HISTORY_BYTE_BUDGET};
