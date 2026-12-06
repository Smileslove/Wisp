//! # Wisp Core
//!
//! Core data models and storage layer for Wisp.
//!
//! ## Architecture
//!
//! - `block.rs` - Block data model (smallest unit of content)
//! - `document.rs` - Document model (collection of blocks)
//! - `workspace.rs` - Workspace management (collection of documents)
//! - `storage.rs` - File system persistence layer
//! - `config.rs` - Application configuration
//! - `error.rs` - Error types

pub mod block;
pub mod config;
pub mod document;
pub mod error;
pub mod storage;
pub mod todo;
pub mod workspace;

pub use block::{Block, LanguageMode};
pub use config::Config;
pub use document::Document;
pub use error::{Error, Result};
pub use storage::{SaveStats, Storage, WorkspaceSave};
pub use todo::{is_todo_language, TodoItem, TodoList, TodoTimeBucket, TODO_LANGUAGE_HINT};
pub use workspace::Workspace;
