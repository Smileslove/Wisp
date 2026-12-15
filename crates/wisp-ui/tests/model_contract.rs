//! Public-contract regression: a UI model need not allocate or expose a full buffer.

use std::borrow::Cow;
use std::cell::Cell;
use wisp_ui::{
    BlockView, DocumentView, EditorOptions, EditorView, SearchResultView, SelectionView,
    ShellState, TextLines, TextPosition, ThemeMode, UiAction, UiModel, UiRenderer,
};

const LOGICAL_LINES: usize = 1_000_000;
// Deliberately much larger than a viewport: this asserts bounded access, not
// the current row height, sidebar preview length, or a precise call count.
const MAX_LINE_REQUESTS_PER_FRAME: usize = 128;

#[derive(Default)]
struct VirtualNote {
    line_requests: Cell<usize>,
}

impl TextLines for VirtualNote {
    fn line_count(&self) -> usize {
        LOGICAL_LINES
    }

    fn line(&self, index: usize) -> Option<Cow<'_, str>> {
        if index >= LOGICAL_LINES {
            return None;
        }
        let requests = self.line_requests.get() + 1;
        self.line_requests.set(requests);
        assert!(
            requests <= MAX_LINE_REQUESTS_PER_FRAME,
            "UI read beyond the visible-line budget"
        );
        Some(Cow::Borrowed("中文\tvisible line 🙂"))
    }
}

impl UiModel for VirtualNote {
    fn workspace_name(&self) -> &str {
        "Virtual workspace"
    }

    fn document_count(&self) -> usize {
        1
    }

    fn document(&self, index: usize) -> Option<DocumentView<'_>> {
        (index == 0).then_some(DocumentView {
            id: "document",
            name: "Virtual note",
            block_count: 1,
            current_block_index: 0,
            dirty: false,
            pinned: false,
        })
    }

    fn block(&self, document: usize, block: usize) -> Option<BlockView<'_>> {
        (document == 0 && block == 0).then_some(BlockView {
            id: "block",
            language: "text",
            language_auto: false,
            stored_text: "",
            revision: 1,
        })
    }

    fn active_document_index(&self) -> Option<usize> {
        Some(0)
    }

    fn open_tab_count(&self) -> usize {
        1
    }

    fn open_tab_document(&self, tab: usize) -> Option<usize> {
        (tab == 0).then_some(0)
    }

    fn active_editor(&self) -> Option<EditorView<'_>> {
        Some(EditorView {
            text: self,
            selection: SelectionView::cursor(TextPosition::new(0, 0)),
            revision: 1,
        })
    }

    fn options(&self) -> EditorOptions {
        EditorOptions::default()
    }

    fn search_result_count(&self) -> usize {
        0
    }

    fn search_result(&self, _: usize) -> Option<SearchResultView<'_>> {
        None
    }
}

#[test]
fn million_line_model_reads_only_visible_text_before_and_after_scroll() -> Result<(), String> {
    let model = VirtualNote::default();
    let mut renderer = UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark)?;
    let mut shell = ShellState::new(ThemeMode::Dark);
    assert!(shell.draw(&mut renderer, &model, "Saved locally"));
    assert!(model.line_requests.get() > 0);
    assert!(shell.hit_regions().iter().any(|(_, action)| matches!(
        action,
        UiAction::EditorPosition {
            line: 0,
            column: 1,
            ..
        }
    )));

    model.line_requests.set(0);
    shell.scroll_y = 100_000.0;
    assert!(shell.draw(&mut renderer, &model, "Saved locally"));
    assert!(model.line_requests.get() > 0);
    assert!(shell.hit_regions().iter().any(|(_, action)| matches!(
        action,
        UiAction::EditorPosition { line, .. } if *line > 1_000
    )));
    Ok(())
}
