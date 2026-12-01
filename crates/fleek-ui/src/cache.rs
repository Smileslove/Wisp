// SPDX-License-Identifier: Apache-2.0

//! Bounded retained data used by the painting components.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fleek_syntax::Language;

use crate::{BlockView, IndentStyle, ThemeMode};

/// Maximum number of inactive block line-offset tables retained at once.
pub(crate) const LINE_OFFSET_CACHE_LIMIT: usize = 4096;
/// Line counts are smaller than byte offsets and cover larger documents.
const LINE_COUNT_CACHE_LIMIT: usize = 16_384;
pub(crate) const LINE_VISUAL_CACHE_LIMIT: usize = 768;
pub(crate) const LINE_VISUAL_CACHE_BYTES: usize = 8 * 1024 * 1024;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LineVisualKey {
    pub(crate) block: u64,
    pub(crate) source_revision: u64,
    pub(crate) line: usize,
    pub(crate) line_hash: u64,
    pub(crate) language: Language,
    pub(crate) theme: ThemeMode,
    pub(crate) indent: IndentStyle,
    pub(crate) scale: u32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SyntaxRun {
    pub(crate) char_start: usize,
    pub(crate) byte_start: usize,
    pub(crate) byte_end: usize,
    pub(crate) color: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct LineVisual {
    pub(crate) positions: Vec<f32>,
    pub(crate) runs: Vec<SyntaxRun>,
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
        self.entries.insert(key, Arc::clone(&visual));
        self.order.push_back(key);
        self.bytes = self.bytes.saturating_add(bytes);
        visual
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PreviewCache {
    pub(crate) block_id: String,
    pub(crate) editor_revision: u64,
    pub(crate) text: Arc<str>,
}

/// All retained caches owned by one [`crate::ShellState`].
#[derive(Debug, Clone, Default)]
pub(crate) struct RenderCaches {
    pub(crate) offsets: LineOffsetCache,
    pub(crate) counts: LineCountCache,
    pub(crate) visuals: LineVisualCache,
    pub(crate) preview: Option<PreviewCache>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_lines_remove_crlf_but_preserve_bare_cr() {
        let crlf = BlockView {
            id: "crlf",
            language: "text",
            stored_text: "first\r\nsecond",
            revision: 1,
        };
        let bare = BlockView {
            id: "bare",
            language: "text",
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
}
