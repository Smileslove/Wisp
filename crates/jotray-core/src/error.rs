//! Error types for Jotray Core

use std::fmt;
use std::io;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// File I/O error
    Io(io::Error),

    /// JSON serialization/deserialization error
    Json(serde_json::Error),

    /// TOML serialization/deserialization error
    Toml(toml::de::Error),

    /// Block not found
    BlockNotFound(String),

    /// Document not found
    DocumentNotFound(String),

    /// Workspace not found
    WorkspaceNotFound(String),

    /// Invalid path
    InvalidPath(PathBuf),

    /// Configuration error
    ConfigError(String),

    /// Generic error message
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "IO error: {}", e),
            Error::Json(e) => write!(f, "JSON error: {}", e),
            Error::Toml(e) => write!(f, "TOML error: {}", e),
            Error::BlockNotFound(id) => write!(f, "Block not found: {}", id),
            Error::DocumentNotFound(id) => write!(f, "Document not found: {}", id),
            Error::WorkspaceNotFound(id) => write!(f, "Workspace not found: {}", id),
            Error::InvalidPath(p) => write!(f, "Invalid path: {}", p.display()),
            Error::ConfigError(msg) => write!(f, "Config error: {}", msg),
            Error::Other(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

impl From<toml::de::Error> for Error {
    fn from(e: toml::de::Error) -> Self {
        Error::Toml(e)
    }
}

impl From<toml::ser::Error> for Error {
    fn from(e: toml::ser::Error) -> Self {
        // Convert serialization error to the same error type
        Error::Other(format!("TOML serialization error: {}", e))
    }
}

impl From<String> for Error {
    fn from(msg: String) -> Self {
        Error::Other(msg)
    }
}

impl From<&str> for Error {
    fn from(msg: &str) -> Self {
        Error::Other(msg.to_string())
    }
}
