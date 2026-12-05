// SPDX-License-Identifier: MIT OR Apache-2.0

//! Narrow adapter over WinC's strict RFC 8259 JSON formatter.
//!
//! Upstream implementation: `winc-core/src/editing/transform/json.rs` at the
//! revision pinned by `vendor/winc/UPSTREAM.json`. No upstream type crosses the
//! public `wisp-format` boundary.

use crate::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatterId,
};
use ropey::Rope;
use winc_core::transform::{reformat_json, JsonError, JsonLayout};
use winc_core::{diff, Selection};

pub(super) fn format_strict_json(
    id: FormatterId,
    request: &FormatRequest,
    cancel: &CancellationToken,
) -> Result<FormatOutcome, FormatError> {
    cancel.check()?;
    let text_len = request.text.chars().count();
    if request.selection.anchor > text_len || request.selection.head > text_len {
        return Err(FormatError::InvalidRange);
    }

    let selection = match &request.scope {
        FormatScope::WholeBlock => Selection::new(0, text_len),
        FormatScope::Selection(range) => {
            if range.start > range.end || range.end > text_len {
                return Err(FormatError::InvalidRange);
            }
            Selection::new(range.start, range.end)
        }
    };
    let indent = request.style.indent.unit();
    let formatted = Rope::from(request.text.as_ref());
    let transaction = reformat_json(
        &formatted,
        selection,
        JsonLayout::Pretty,
        &indent,
        request.style.line_ending.as_str(),
        matches!(request.scope, FormatScope::WholeBlock),
    )
    .map_err(map_json_error)?;

    let Some(transaction) = transaction else {
        return Ok(FormatOutcome::Unchanged { formatter: id });
    };
    cancel.check()?;
    if transaction.changes.is_empty() {
        return Ok(FormatOutcome::Unchanged { formatter: id });
    }
    let mapped = diff::map_positions(
        &transaction.changes,
        &[request.selection.anchor, request.selection.head],
    );
    if mapped.len() != 2 {
        return Err(FormatError::Invariant("selection mapping length changed"));
    }
    let edits = transaction
        .changes
        .into_iter()
        .map(|change| {
            let removed_chars = change.removed.chars().count();
            FormatEdit {
                range: change.start..change.start + removed_chars,
                removed: change.removed,
                replacement: change.inserted,
            }
        })
        .collect();
    Ok(FormatOutcome::Changed {
        formatter: id,
        edits,
        selection: CharSelection::new(mapped[0], mapped[1]),
    })
}

fn map_json_error(error: JsonError) -> FormatError {
    match error {
        JsonError::NotFound => FormatError::JsonNotFound,
        JsonError::Invalid(offset) => FormatError::InvalidJson { offset },
        JsonError::Incomplete => FormatError::IncompleteJson,
        JsonError::TooDeep => FormatError::JsonTooDeep,
    }
}
