// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded retained data used by the painting components.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use wisp_syntax::{
    highlight_document, highlight_line, start_state, supports_document_highlight,
    DocumentHighlight, Language, LineState, TokenKind, DOCUMENT_HIGHLIGHT_MAX_BYTES,
    DOCUMENT_HIGHLIGHT_MAX_LINES,
};

use crate::{BlockView, IndentStyle, SyntaxLine};

/// Maximum number of inactive block line-offset tables retained at once.
pub(crate) const LINE_OFFSET_CACHE_LIMIT: usize = 4096;
/// Line counts are smaller than byte offsets and cover larger documents.
const LINE_COUNT_CACHE_LIMIT: usize = 16_384;
pub(crate) const LINE_VISUAL_CACHE_LIMIT: usize = 768;
pub(crate) const LINE_VISUAL_CACHE_BYTES: usize = 8 * 1024 * 1024;
/// Maximum number of whole-block `limn-hl` highlight tables retained at once.
const BLOCK_HIGHLIGHT_CACHE_LIMIT: usize = 128;
/// Estimated heap byte budget for whole-block highlight tables.
const BLOCK_HIGHLIGHT_CACHE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of block/source state machines retained at once.
pub(crate) const LINE_STATE_CACHE_LIMIT: usize = 256;
/// Exact line-state checkpoints retained for one block/source generation.
const LINE_STATE_CHECKPOINT_LIMIT: usize = 512;
/// Long forward scans retain sparse checkpoints as well as visible-line states.
const LINE_STATE_CHECKPOINT_STRIDE: usize = 64;

#[derive(Debug, Clone)]
struct LineOffsetEntry {
    revision: u64,
    offsets: Vec<usize>,
}

/// Inactive-block byte offsets, FIFO-bounded by entry count.
///
/// Line counts use a separate, lighter cache so large documents do not evict
/// visible offset tables before their block is painted.
#[derive(Debug, Clone, Default)]
pub(crate) struct LineOffsetCache {
    entries: HashMap<String, LineOffsetEntry>,
    order: VecDeque<String>,
}

impl LineOffsetCache {
    pub(crate) fn ensure(&mut self, block: BlockView<'_>) {
        let revision = block.revision;
        if self
            .entries
            .get(block.id)
            .is_some_and(|entry| entry.revision == revision)
        {
            return;
        }

        let mut offsets = Vec::with_capacity(block.stored_text.matches('\n').count() + 1);
        offsets.push(0);
        offsets.extend(
            block
                .stored_text
                .match_indices('\n')
                .map(|(byte, _)| byte.saturating_add(1)),
        );
        if !self.entries.contains_key(block.id) {
            self.order.push_back(block.id.to_owned());
        }
        self.entries
            .insert(block.id.to_owned(), LineOffsetEntry { revision, offsets });
        while self.entries.len() > LINE_OFFSET_CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }

    /// Read a line after [`Self::ensure`]. LF and the CR in CRLF are removed;
    /// a terminal bare CR remains document text.
    pub(crate) fn line<'a>(&self, block: BlockView<'a>, index: usize) -> &'a str {
        let Some(entry) = self.entries.get(block.id) else {
            return "";
        };
        let Some(&start) = entry.offsets.get(index) else {
            return "";
        };
        let next = entry.offsets.get(index + 1).copied();
        let end = next.map_or(block.stored_text.len(), |next| next.saturating_sub(1));
        let raw = &block.stored_text[start..end];
        if next.is_some() {
            raw.strip_suffix('\r').unwrap_or(raw)
        } else {
            raw
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct LineCountEntry {
    revision: u64,
    lines: usize,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LineCountCache {
    entries: HashMap<String, LineCountEntry>,
    order: VecDeque<String>,
}

impl LineCountCache {
    pub(crate) fn line_count(&mut self, block: BlockView<'_>) -> usize {
        let revision = block.revision;
        if let Some(entry) = self
            .entries
            .get(block.id)
            .filter(|entry| entry.revision == revision)
        {
            return entry.lines;
        }
        let lines = block.stored_text.matches('\n').count().saturating_add(1);
        if !self.entries.contains_key(block.id) {
            self.order.push_back(block.id.to_owned());
        }
        self.entries
            .insert(block.id.to_owned(), LineCountEntry { revision, lines });
        while self.entries.len() > LINE_COUNT_CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        lines
    }
}

/// Text projection supplying a painted block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TextSourceKind {
    /// Unsynchronized active editor Rope exposed through [`crate::TextLines`].
    ActiveEditor,
    /// Last synchronized text stored on [`crate::BlockView`].
    StoredBlock,
}

/// Stable, collision-safe identity for retained syntax and visual data.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct TextSourceKey {
    pub(crate) block_id: Arc<str>,
    pub(crate) kind: TextSourceKind,
}

impl TextSourceKey {
    pub(crate) fn new(block_id: &str, kind: TextSourceKind) -> Self {
        Self {
            block_id: Arc::from(block_id),
            kind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedLineState {
    pub(crate) state: LineState,
    pub(crate) exact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StatePoint {
    /// Logical line whose input state this point represents.
    line: usize,
    state: LineState,
}

#[derive(Debug, Clone)]
struct LineStateEntry {
    revision: u64,
    language: Language,
    cursor: StatePoint,
    checkpoints: VecDeque<StatePoint>,
}

impl LineStateEntry {
    fn new(revision: u64, language: Language) -> Self {
        let start = StatePoint {
            line: 0,
            state: start_state(language),
        };
        Self {
            revision,
            language,
            cursor: start,
            checkpoints: VecDeque::from([start]),
        }
    }

    /// Discard states at and after an edited line.
    ///
    /// The first integration calls this with zero whenever the source revision
    /// changes. Keeping the boundary explicit lets a future model-provided
    /// changed-line hint preserve the known prefix without changing cache keys.
    fn invalidate_from(&mut self, line: usize) {
        self.checkpoints.retain(|point| point.line <= line);
        let fallback = StatePoint {
            line: 0,
            state: start_state(self.language),
        };
        self.cursor = self
            .checkpoints
            .iter()
            .copied()
            .filter(|point| point.line <= line)
            .max_by_key(|point| point.line)
            .unwrap_or(fallback);
        if self.checkpoints.front().is_none_or(|point| point.line != 0) {
            self.checkpoints.push_front(fallback);
        }
    }

    fn best_point(&self, target: usize) -> StatePoint {
        let start = StatePoint {
            line: 0,
            state: start_state(self.language),
        };
        self.checkpoints
            .iter()
            .copied()
            .chain(std::iter::once(self.cursor))
            .filter(|point| point.line <= target)
            .max_by_key(|point| point.line)
            .unwrap_or(start)
    }

    fn remember(&mut self, point: StatePoint) {
        if let Some(existing) = self
            .checkpoints
            .iter_mut()
            .find(|existing| existing.line == point.line)
        {
            *existing = point;
        } else {
            while self.checkpoints.len() >= LINE_STATE_CHECKPOINT_LIMIT {
                // Keep the document start so every approximation can eventually
                // converge to an exact state after enough bounded frames.
                let remove = usize::from(
                    self.checkpoints
                        .front()
                        .is_some_and(|first| first.line == 0),
                );
                self.checkpoints.remove(remove);
            }
            self.checkpoints.push_back(point);
        }
        if point.line >= self.cursor.line {
            self.cursor = point;
        }
    }
}

/// Bounded exact lexical state retained independently for active and stored text.
#[derive(Debug, Clone, Default)]
pub(crate) struct LineStateCache {
    entries: HashMap<TextSourceKey, LineStateEntry>,
    order: VecDeque<TextSourceKey>,
}

impl LineStateCache {
    fn ensure_generation(&mut self, key: &TextSourceKey, revision: u64, language: Language) {
        if let Some(entry) = self.entries.get_mut(key) {
            if entry.language != language {
                *entry = LineStateEntry::new(revision, language);
            } else if entry.revision != revision {
                entry.revision = revision;
                entry.invalidate_from(0);
            }
            return;
        }

        self.entries
            .insert(key.clone(), LineStateEntry::new(revision, language));
        self.order.push_back(key.clone());
        while self.entries.len() > LINE_STATE_CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }

    /// Resolve the input state for `target`, scanning at most the caller's
    /// remaining per-frame line budget. An inexact result is deliberately Normal;
    /// callers must request another frame until `exact` becomes true.
    pub(crate) fn resolve_state<'a>(
        &mut self,
        key: &TextSourceKey,
        revision: u64,
        language: Language,
        target: usize,
        budget: &mut usize,
        mut line_at: impl FnMut(usize) -> Option<SyntaxLine<'a>>,
    ) -> ResolvedLineState {
        self.ensure_generation(key, revision, language);
        let Some(entry) = self.entries.get_mut(key) else {
            return ResolvedLineState {
                state: start_state(language),
                exact: target == 0,
            };
        };
        if matches!(
            language,
            Language::Text | Language::Unknown | Language::Csv | Language::Tsv
        ) {
            let point = StatePoint {
                line: target,
                state: start_state(language),
            };
            entry.remember(point);
            return ResolvedLineState {
                state: point.state,
                exact: true,
            };
        }
        entry.cursor = entry.best_point(target);

        while entry.cursor.line < target && *budget > 0 {
            let next_state = match line_at(entry.cursor.line) {
                Some(SyntaxLine::Complete(content)) => {
                    highlight_line(language, content.as_ref(), entry.cursor.state).next_state
                }
                // This is WinC's long-line policy: do not infer a state from a
                // truncated prefix because it may end inside a string/comment.
                Some(SyntaxLine::TooLong) => entry.cursor.state,
                None => highlight_line(language, "", entry.cursor.state).next_state,
            };
            entry.cursor = StatePoint {
                line: entry.cursor.line + 1,
                state: next_state,
            };
            *budget -= 1;
            if entry
                .cursor
                .line
                .is_multiple_of(LINE_STATE_CHECKPOINT_STRIDE)
                || entry.cursor.line == target
            {
                entry.remember(entry.cursor);
            }
        }

        if entry.cursor.line == target {
            entry.remember(entry.cursor);
            ResolvedLineState {
                state: entry.cursor.state,
                exact: true,
            }
        } else {
            ResolvedLineState {
                state: LineState::default(),
                exact: false,
            }
        }
    }

    /// Retain an exact state produced while visible lines were highlighted
    /// sequentially from an exact starting state.
    pub(crate) fn remember_state(
        &mut self,
        key: &TextSourceKey,
        revision: u64,
        language: Language,
        line: usize,
        state: LineState,
    ) {
        self.ensure_generation(key, revision, language);
        if let Some(entry) = self.entries.get_mut(key) {
            entry.remember(StatePoint { line, state });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LineVisualKey {
    pub(crate) source: TextSourceKey,
    pub(crate) source_revision: u64,
    pub(crate) line: usize,
    pub(crate) line_hash: u64,
    pub(crate) language: Language,
    pub(crate) input_state: LineState,
    pub(crate) indent: IndentStyle,
    pub(crate) font_size: u32,
    pub(crate) font_revision: u64,
    pub(crate) scale: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SyntaxRun {
    pub(crate) char_start: usize,
    pub(crate) char_end: usize,
    pub(crate) byte_start: usize,
    pub(crate) byte_end: usize,
    pub(crate) kind: TokenKind,
}

#[derive(Debug, Clone)]
pub(crate) struct LineVisual {
    pub(crate) positions: Vec<f32>,
    pub(crate) runs: Vec<SyntaxRun>,
    pub(crate) next_state: LineState,
}

impl LineVisual {
    pub(crate) fn estimated_bytes(&self) -> usize {
        self.positions
            .capacity()
            .saturating_mul(std::mem::size_of::<f32>())
            .saturating_add(
                self.runs
                    .capacity()
                    .saturating_mul(std::mem::size_of::<SyntaxRun>()),
            )
    }
}

/// Visible-line geometry bounded by both entry count and estimated heap bytes.
#[derive(Debug, Clone, Default)]
pub(crate) struct LineVisualCache {
    pub(crate) entries: HashMap<LineVisualKey, Arc<LineVisual>>,
    order: VecDeque<LineVisualKey>,
    pub(crate) bytes: usize,
}

impl LineVisualCache {
    pub(crate) fn get_or_insert_with(
        &mut self,
        key: LineVisualKey,
        build: impl FnOnce() -> LineVisual,
    ) -> Arc<LineVisual> {
        if let Some(visual) = self.entries.get(&key) {
            return Arc::clone(visual);
        }
        let visual = Arc::new(build());
        let bytes = visual.estimated_bytes();
        if bytes > LINE_VISUAL_CACHE_BYTES {
            return visual;
        }
        while self.entries.len() >= LINE_VISUAL_CACHE_LIMIT
            || self.bytes.saturating_add(bytes) > LINE_VISUAL_CACHE_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(removed.estimated_bytes());
            }
        }
        self.entries.insert(key.clone(), Arc::clone(&visual));
        self.order.push_back(key);
        self.bytes = self.bytes.saturating_add(bytes);
        visual
    }
}

#[derive(Debug, Clone)]
struct BlockHighlightEntry {
    revision: u64,
    language: Language,
    highlight: Option<Arc<DocumentHighlight>>,
    bytes: usize,
}

/// Bounded whole-block `limn-hl` highlight cache keyed by text source.
///
/// Oversized blocks and specialized languages return `None` so callers fall
/// back cleanly to [`LineStateCache`] and lazy line-by-line highlighting.
#[derive(Debug, Clone, Default)]
pub(crate) struct BlockHighlightCache {
    entries: HashMap<TextSourceKey, BlockHighlightEntry>,
    order: VecDeque<TextSourceKey>,
    bytes: usize,
}

impl BlockHighlightCache {
    fn insert(&mut self, key: TextSourceKey, entry: BlockHighlightEntry) {
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(previous.bytes);
            self.order.retain(|existing| existing != &key);
        }
        let entry_bytes = entry.bytes;
        if entry_bytes > BLOCK_HIGHLIGHT_CACHE_BYTES {
            return;
        }
        while self.entries.len() >= BLOCK_HIGHLIGHT_CACHE_LIMIT
            || self.bytes.saturating_add(entry_bytes) > BLOCK_HIGHLIGHT_CACHE_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(removed.bytes);
            }
        }
        self.entries.insert(key.clone(), entry);
        self.order.push_back(key);
        self.bytes = self.bytes.saturating_add(entry_bytes);
    }

    pub(crate) fn get_or_build_stored(
        &mut self,
        key: &TextSourceKey,
        revision: u64,
        language: Language,
        text: &str,
    ) -> Option<Arc<DocumentHighlight>> {
        if !supports_document_highlight(language) || text.len() > DOCUMENT_HIGHLIGHT_MAX_BYTES {
            return None;
        }
        if let Some(entry) = self.entries.get(key) {
            if entry.revision == revision && entry.language == language {
                return entry.highlight.clone();
            }
        }
        let highlight = highlight_document(language, text).map(Arc::new);
        let bytes = highlight.as_ref().map_or(0, |doc| doc.estimated_bytes());
        self.insert(
            key.clone(),
            BlockHighlightEntry {
                revision,
                language,
                highlight: highlight.clone(),
                bytes,
            },
        );
        highlight
    }

    pub(crate) fn get_or_build_active<'a>(
        &mut self,
        key: &TextSourceKey,
        revision: u64,
        language: Language,
        line_count: usize,
        mut line_at: impl FnMut(usize) -> Option<Cow<'a, str>>,
    ) -> Option<Arc<DocumentHighlight>> {
        if !supports_document_highlight(language) || line_count > DOCUMENT_HIGHLIGHT_MAX_LINES {
            return None;
        }
        if let Some(entry) = self.entries.get(key) {
            if entry.revision == revision && entry.language == language {
                return entry.highlight.clone();
            }
        }

        let mut assembled = String::new();
        let mut within_budget = true;
        for index in 0..line_count {
            if index > 0 {
                if assembled.len() + 1 > DOCUMENT_HIGHLIGHT_MAX_BYTES {
                    within_budget = false;
                    break;
                }
                assembled.push('\n');
            }
            if let Some(line) = line_at(index) {
                if assembled.len().saturating_add(line.len()) > DOCUMENT_HIGHLIGHT_MAX_BYTES {
                    within_budget = false;
                    break;
                }
                assembled.push_str(line.as_ref());
            }
        }

        let highlight = if within_budget {
            highlight_document(language, &assembled).map(Arc::new)
        } else {
            None
        };
        let bytes = highlight.as_ref().map_or(0, |doc| doc.estimated_bytes());
        self.insert(
            key.clone(),
            BlockHighlightEntry {
                revision,
                language,
                highlight: highlight.clone(),
                bytes,
            },
        );
        highlight
    }
}

/// All retained caches owned by one [`crate::ShellState`].
#[derive(Debug, Clone, Default)]
pub(crate) struct RenderCaches {
    pub(crate) offsets: LineOffsetCache,
    pub(crate) counts: LineCountCache,
    pub(crate) blocks: BlockHighlightCache,
    pub(crate) states: LineStateCache,
    pub(crate) visuals: LineVisualCache,
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;

    #[test]
    fn inactive_lines_remove_crlf_but_preserve_bare_cr() {
        let crlf = BlockView {
            id: "crlf",
            language: "text",
            language_auto: false,
            stored_text: "first\r\nsecond",
            revision: 1,
        };
        let bare = BlockView {
            id: "bare",
            language: "text",
            language_auto: false,
            stored_text: "body\r",
            revision: 1,
        };
        let mut cache = LineOffsetCache::default();
        cache.ensure(crlf);
        cache.ensure(bare);
        assert_eq!(cache.line(crlf, 0), "first");
        assert_eq!(cache.line(crlf, 1), "second");
        assert_eq!(cache.line(bare, 0), "body\r");
    }

    #[test]
    fn line_states_isolate_active_and_stored_sources_with_the_same_block_revision() {
        let mut cache = LineStateCache::default();
        let active = TextSourceKey::new("same", TextSourceKind::ActiveEditor);
        let stored = TextSourceKey::new("same", TextSourceKind::StoredBlock);
        let active_lines = ["/*", "active comment"];
        let stored_lines = ["let stored = true;", "let plain = true;"];
        let mut active_budget = 1;
        let active_state =
            cache.resolve_state(&active, 7, Language::Rust, 1, &mut active_budget, |index| {
                active_lines
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            });
        let mut stored_budget = 1;
        let stored_state =
            cache.resolve_state(&stored, 7, Language::Rust, 1, &mut stored_budget, |index| {
                stored_lines
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            });

        assert!(active_state.exact);
        assert!(active_state.state.is_quoted());
        assert!(stored_state.exact);
        assert!(stored_state.state.is_normal());
        assert_eq!(cache.entries.len(), 2);
    }

    #[test]
    fn line_state_budget_advances_across_frames_and_revision_rebuilds_from_start() {
        let mut cache = LineStateCache::default();
        let source = TextSourceKey::new("deep", TextSourceKind::ActiveEditor);
        let lines = ["/*", "one", "two", "three", "four", "five"];

        let mut first_budget = 2;
        let first =
            cache.resolve_state(&source, 1, Language::Rust, 5, &mut first_budget, |index| {
                lines
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            });
        assert!(!first.exact);
        assert!(first.state.is_normal());

        let mut second_budget = 2;
        let second =
            cache.resolve_state(&source, 1, Language::Rust, 5, &mut second_budget, |index| {
                lines
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            });
        assert!(!second.exact);

        let mut third_budget = 2;
        let third =
            cache.resolve_state(&source, 1, Language::Rust, 5, &mut third_budget, |index| {
                lines
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            });
        assert!(third.exact);
        assert!(third.state.is_quoted());

        let replacement = ["let value = 1;", "plain"];
        let mut replacement_budget = 1;
        let rebuilt = cache.resolve_state(
            &source,
            2,
            Language::Rust,
            1,
            &mut replacement_budget,
            |index| {
                replacement
                    .get(index)
                    .copied()
                    .map(|line| SyntaxLine::Complete(Cow::Borrowed(line)))
            },
        );
        assert!(rebuilt.exact);
        assert!(rebuilt.state.is_normal());
    }

    #[test]
    fn overlong_lines_preserve_the_incoming_lexical_state() {
        let mut cache = LineStateCache::default();
        let source = TextSourceKey::new("long", TextSourceKind::ActiveEditor);
        let mut budget = 2;
        let resolved =
            cache.resolve_state(
                &source,
                1,
                Language::Rust,
                2,
                &mut budget,
                |index| match index {
                    0 => Some(SyntaxLine::Complete(Cow::Borrowed("/* open"))),
                    1 => Some(SyntaxLine::TooLong),
                    _ => None,
                },
            );

        assert!(resolved.exact);
        assert!(resolved.state.is_quoted());
    }

    #[test]
    fn line_state_cache_is_bounded_by_source_count() {
        let mut cache = LineStateCache::default();
        for index in 0..LINE_STATE_CACHE_LIMIT + 3 {
            let source = TextSourceKey::new(&format!("block-{index}"), TextSourceKind::StoredBlock);
            let mut budget = 0;
            let resolved =
                cache.resolve_state(&source, 1, Language::Text, 0, &mut budget, |_| None);
            assert!(resolved.exact);
        }
        assert_eq!(cache.entries.len(), LINE_STATE_CACHE_LIMIT);
    }

    #[test]
    fn visual_key_distinguishes_input_state_language_and_source_projection() {
        let normal = start_state(Language::Rust);
        let quoted = highlight_line(Language::Rust, "/*", normal).next_state;
        let make_key = |kind, language, input_state| LineVisualKey {
            source: TextSourceKey::new("shared", kind),
            source_revision: 3,
            line: 4,
            line_hash: 5,
            language,
            input_state,
            indent: IndentStyle::Spaces(4),
            font_size: 14,
            font_revision: 0,
            scale: 1.0f32.to_bits(),
        };

        assert_ne!(
            make_key(TextSourceKind::ActiveEditor, Language::Rust, normal),
            make_key(TextSourceKind::ActiveEditor, Language::Rust, quoted)
        );
        assert_ne!(
            make_key(TextSourceKind::ActiveEditor, Language::Rust, normal),
            make_key(TextSourceKind::ActiveEditor, Language::Python, normal)
        );
        assert_ne!(
            make_key(TextSourceKind::ActiveEditor, Language::Rust, normal),
            make_key(TextSourceKind::StoredBlock, Language::Rust, normal)
        );
    }

    #[test]
    fn block_highlight_cache_reuses_revisions_and_skips_oversized_blocks() {
        let mut cache = BlockHighlightCache::default();
        let key = TextSourceKey::new("block-1", TextSourceKind::ActiveEditor);
        let lines = ["/* open", "inside comment", "close */ fn main() {}"];

        let mut reads = 0usize;
        let first = cache
            .get_or_build_active(&key, 1, Language::Rust, lines.len(), |i| {
                reads += 1;
                Some(Cow::Borrowed(lines[i]))
            })
            .expect("small rust block uses whole-block highlighting");
        assert_eq!(reads, 3);
        assert!(first
            .line_tokens(1)
            .iter()
            .any(|token| token.kind == TokenKind::Comment));

        let second = cache
            .get_or_build_active(&key, 1, Language::Rust, lines.len(), |_| {
                reads += 1;
                None
            })
            .expect("cached revision must reuse highlight without reading lines");
        assert_eq!(reads, 3);
        assert!(Arc::ptr_eq(&first, &second));

        // Oversized line count must return None without reading a single line.
        let mut huge_reads = 0usize;
        let huge_key = TextSourceKey::new("huge", TextSourceKind::ActiveEditor);
        let oversized = cache.get_or_build_active(
            &huge_key,
            1,
            Language::Rust,
            DOCUMENT_HIGHLIGHT_MAX_LINES + 1,
            |_| {
                huge_reads += 1;
                Some(Cow::Borrowed("let x = 1;"))
            },
        );
        assert!(oversized.is_none());
        assert_eq!(huge_reads, 0);
    }
}
