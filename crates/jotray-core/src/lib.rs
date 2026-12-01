//! # Jotray Core
//!
//! Core data models and storage layer for Jotray.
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
pub mod workspace;

pub use block::{Block, LanguageMode};
pub use config::Config;
pub use document::Document;
pub use error::{Error, Result};
pub use storage::{SaveStats, Storage, WorkspaceSave};
pub use workspace::Workspace;
