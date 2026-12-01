// SPDX-License-Identifier: Apache-2.0

//! Semantic actions emitted by shell hit testing.

use crate::{IndentStyle, LineEnding};

/// Application or shell action associated with a hit region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    /// Open or close the compact settings menu in the bottom status bar.
    ToggleSettingsMenu,
    /// Show or hide the complete sidebar island.
    ToggleSidebar,
    /// Create a new workspace document.
    NewDocument,
    /// Select a document by workspace document index.
    SelectDocument(usize),
    /// Select a block by index within the active document.
    SelectBlock(usize),
    /// Append a block to the active document.
    NewBlock,
    /// Switch between light and dark themes locally.
    ToggleTheme,
    /// Switch the sidebar to its notes segment locally.
    ShowNotes,
    /// Switch the sidebar to its search segment locally.
    ShowSearch,
    /// Open the sidebar search segment and focus its query locally.
    FocusSearch,
    /// Clear the local search query.
    ClearSearch,
    /// Open or close the language status menu locally.
    ToggleLanguageMenu,
    /// Open or close the line-ending status menu locally.
    ToggleLineEndingMenu,
    /// Open or close the indentation status menu locally.
    ToggleIndentMenu,
    /// Close the tab for a workspace document index.
    CloseDocument(usize),
    /// Reopen the most recently closed document tab.
    ReopenClosedDocument,
    /// Reopen all workspace documents as tabs.
    ShowAllDocuments,
    /// Move an open tab between workspace document indices.
    ///
    /// The application resolves both workspace indices to stable document IDs
    /// before changing the separate open-tab order. Workspace indices must
    /// remain valid while a pointer gesture is being handled.
    ReorderDocument {
        /// Workspace document index at drag start.
        from: usize,
        /// Workspace document index at the drop slot.
        to: usize,
    },
    /// Select an application-provided result by search-result list index.
    SelectSearchResult(usize),
    /// Set the active block's canonical language hint.
    SetLanguage(&'static str),
    /// Set the active document's line-ending convention.
    SetLineEnding(LineEnding),
    /// Set the active document's indentation convention.
    SetIndent(IndentStyle),
    /// Place the editor selection in the active document.
    EditorPosition {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line.
        line: usize,
        /// Zero-based Unicode-scalar column.
        column: usize,
    },
}

/// Compatibility name for existing shell integrations.
pub type HitTarget = UiAction;
