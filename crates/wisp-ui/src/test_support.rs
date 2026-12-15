use std::borrow::Cow;

use crate::{
    BlockView, DocumentView, EditorOptions, EditorView, SearchResultView, SelectionView,
    ShortcutView, TextLines, TextPosition, TypographyOptions, UiModel,
};

#[derive(Clone)]
pub(crate) struct MockBlock {
    pub id: String,
    pub language: String,
    pub language_auto: bool,
    pub text: String,
    pub revision: u64,
}

impl MockBlock {
    pub fn new(
        id: impl Into<String>,
        language: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            language: language.into(),
            language_auto: false,
            text: text.into(),
            revision: 1,
        }
    }
}

#[derive(Clone)]
pub(crate) struct MockDocument {
    pub id: String,
    pub name: String,
    pub blocks: Vec<MockBlock>,
    pub current_block: usize,
    pub dirty: bool,
}

#[derive(Clone, Default)]
pub(crate) struct MockText(pub String);

impl TextLines for MockText {
    fn line_count(&self) -> usize {
        self.0.matches('\n').count().saturating_add(1)
    }

    fn line(&self, index: usize) -> Option<Cow<'_, str>> {
        let mut start = 0usize;
        for current in 0..self.line_count() {
            let tail = &self.0[start..];
            let newline = tail.find('\n');
            let end = newline.map_or(self.0.len(), |offset| start + offset);
            if current == index {
                let raw = &self.0[start..end];
                let line = if newline.is_some() {
                    raw.strip_suffix('\r').unwrap_or(raw)
                } else {
                    raw
                };
                return Some(Cow::Borrowed(line));
            }
            start = end.saturating_add(1);
        }
        None
    }
}

#[derive(Clone)]
pub(crate) struct MockSearchResult {
    pub document_index: usize,
    pub block_index: usize,
    pub line: usize,
    pub column: usize,
    pub preview: String,
}

#[derive(Clone)]
pub(crate) struct MockModel {
    pub workspace_name: String,
    pub documents: Vec<MockDocument>,
    pub active_document: Option<usize>,
    pub open_tabs: Vec<usize>,
    pub editor_text: MockText,
    pub selection: SelectionView,
    pub editor_revision: u64,
    pub options: EditorOptions,
    pub typography: TypographyOptions<'static>,
    pub search_results: Vec<MockSearchResult>,
    pub shortcuts: &'static [ShortcutView<'static>],
}

impl Default for MockModel {
    fn default() -> Self {
        Self {
            workspace_name: "Notes".to_owned(),
            documents: Vec::new(),
            active_document: None,
            open_tabs: Vec::new(),
            editor_text: MockText::default(),
            selection: SelectionView::cursor(TextPosition::default()),
            editor_revision: 0,
            options: EditorOptions::default(),
            typography: TypographyOptions::default(),
            search_results: Vec::new(),
            shortcuts: &[],
        }
    }
}

impl MockModel {
    pub fn mixed() -> Self {
        let blocks = vec![
            MockBlock::new("active", "text", "alpha βeta"),
            MockBlock::new("inactive", "rust", "a界🙂z"),
        ];
        Self {
            documents: vec![MockDocument {
                id: "inbox".to_owned(),
                name: "Inbox".to_owned(),
                blocks,
                current_block: 0,
                dirty: false,
            }],
            active_document: Some(0),
            open_tabs: vec![0],
            editor_text: MockText("alpha βeta".to_owned()),
            selection: SelectionView::cursor(TextPosition::new(0, 10)),
            editor_revision: 1,
            ..Self::default()
        }
    }
}

impl UiModel for MockModel {
    fn workspace_name(&self) -> &str {
        &self.workspace_name
    }

    fn document_count(&self) -> usize {
        self.documents.len()
    }

    fn document(&self, index: usize) -> Option<DocumentView<'_>> {
        let document = self.documents.get(index)?;
        Some(DocumentView {
            id: &document.id,
            name: &document.name,
            block_count: document.blocks.len(),
            current_block_index: document.current_block,
            dirty: document.dirty,
            pinned: false,
        })
    }

    fn block(&self, document: usize, block: usize) -> Option<BlockView<'_>> {
        let block = self.documents.get(document)?.blocks.get(block)?;
        Some(BlockView {
            id: &block.id,
            language: &block.language,
            language_auto: block.language_auto,
            stored_text: &block.text,
            revision: block.revision,
        })
    }

    fn active_document_index(&self) -> Option<usize> {
        self.active_document
    }

    fn open_tab_count(&self) -> usize {
        self.open_tabs.len()
    }

    fn open_tab_document(&self, tab: usize) -> Option<usize> {
        self.open_tabs.get(tab).copied()
    }

    fn active_editor(&self) -> Option<EditorView<'_>> {
        let document = self.active_document?;
        self.open_tabs.contains(&document).then_some(EditorView {
            text: &self.editor_text,
            selection: self.selection,
            revision: self.editor_revision,
        })
    }

    fn options(&self) -> EditorOptions {
        self.options
    }

    fn typography(&self) -> TypographyOptions<'_> {
        self.typography
    }

    fn shortcuts(&self) -> &[ShortcutView<'static>] {
        self.shortcuts
    }

    fn search_result_count(&self) -> usize {
        self.search_results.len()
    }

    fn search_result(&self, index: usize) -> Option<SearchResultView<'_>> {
        let result = self.search_results.get(index)?;
        Some(SearchResultView {
            document_index: result.document_index,
            block_index: result.block_index,
            line: result.line,
            column: result.column,
            preview: &result.preview,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_lines_remove_crlf_but_preserve_bare_cr() {
        let crlf = MockText("first\r\nsecond".to_owned());
        let bare = MockText("body\r".to_owned());
        assert_eq!(crlf.line(0).as_deref(), Some("first"));
        assert_eq!(crlf.line(1).as_deref(), Some("second"));
        assert_eq!(bare.line(0).as_deref(), Some("body\r"));
    }
}
