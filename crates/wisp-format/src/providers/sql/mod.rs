// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in, zero-dependency SQL formatter provider.

mod formatter;
mod lexer;

use super::output::outcome_from_output;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatScope, FormatterDescriptor,
    FormatterId, FormatterProvider,
};
use ropey::Rope;
use wisp_syntax::Language;

const ID: FormatterId = FormatterId("wisp-sql");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "SQL（内置）",
    languages: &[Language::Sql],
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct SqlFormatter;

impl FormatterProvider for SqlFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        cancel.check()?;
        let rope = Rope::from(request.text.as_ref());
        let range = match &request.scope {
            FormatScope::WholeBlock => 0..rope.len_chars(),
            FormatScope::Selection(selection) => selection.clone(),
        };
        if range.start > range.end || range.end > rope.len_chars() {
            return Err(FormatError::InvalidRange);
        }
        let original = rope.slice(range.clone()).to_string();
        if original.trim().is_empty() {
            return Ok(FormatOutcome::Unchanged { formatter: ID });
        }

        let formatted = formatter::format_sql(&original, request.style.indent, cancel)?;
        cancel.check()?;
        outcome_from_output(ID, request, range, original, formatted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
    use std::sync::Arc;

    fn run_sql(text: &str, indent: IndentStyle) -> String {
        let request = FormatRequest {
            text: Arc::from(text),
            language: Language::Sql,
            raw_language_hint: None,
            language_origin: LanguageOrigin::Manual,
            scope: FormatScope::WholeBlock,
            selection: CharSelection::caret(0),
            style: FormatStyle {
                indent,
                line_ending: LineEnding::Lf,
            },
        };
        let outcome = SqlFormatter
            .format(&request, &CancellationToken::default())
            .expect("format sql");
        match outcome {
            FormatOutcome::Unchanged { .. } => text.to_owned(),
            FormatOutcome::Changed { edits, .. } => {
                assert_eq!(edits.len(), 1);
                edits[0].replacement.clone()
            }
        }
    }

    #[test]
    fn formats_select_join_where_and_order_clauses() {
        let input = "select u.id, u.name, count(o.id) as order_count from users u left join orders o on o.user_id = u.id where u.active = true and o.total >= 100 group by u.id, u.name order by order_count desc limit 20;";
        let formatted = run_sql(input, IndentStyle::Spaces(2));
        let expected = "\
SELECT
  u.id,
  u.name,
  count(o.id) AS order_count
FROM users u
LEFT JOIN orders o ON o.user_id = u.id
WHERE u.active = TRUE
  AND o.total >= 100
GROUP BY u.id,
  u.name
ORDER BY order_count DESC
LIMIT 20;";
        assert_eq!(formatted, expected);
        // Must be idempotent.
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(2)), formatted);
    }

    #[test]
    fn keeps_simple_select_and_functions_compact() {
        let input = "select count(*) from notes where id in (1, 2, 3) and created_at between '2026-01-01' and '2026-12-31';";
        let formatted = run_sql(input, IndentStyle::Spaces(2));
        let expected = "\
SELECT count(*)
FROM notes
WHERE id IN (1, 2, 3)
  AND created_at BETWEEN '2026-01-01' AND '2026-12-31';";
        assert_eq!(formatted, expected);
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(2)), formatted);
    }

    #[test]
    fn expands_subquery_cte_and_create_table() {
        let cte = "with active_users as (select id, email from users where active = true) select id, email from active_users;";
        let formatted_cte = run_sql(cte, IndentStyle::Spaces(2));
        assert!(formatted_cte.contains("WITH active_users AS (\n  SELECT\n    id,\n    email\n  FROM users\n  WHERE active = TRUE\n)"));
        assert_eq!(
            run_sql(&formatted_cte, IndentStyle::Spaces(2)),
            formatted_cte
        );

        let ddl = "create table notes (id bigint primary key, title text not null, updated_at timestamptz default now());";
        let formatted_ddl = run_sql(ddl, IndentStyle::Spaces(2));
        let expected_ddl = "\
CREATE TABLE notes (
  id bigint PRIMARY KEY,
  title text NOT NULL,
  updated_at timestamptz DEFAULT now()
);";
        assert_eq!(formatted_ddl, expected_ddl);
        assert_eq!(
            run_sql(&formatted_ddl, IndentStyle::Spaces(2)),
            formatted_ddl
        );
    }

    #[test]
    fn preserves_postgres_casts_json_arrows_strings_and_comments() {
        let input = "select payload->>'title' as title, id::text from events -- keep comment\nwhere note = 'it''s ok' and status != 'deleted';";
        let formatted = run_sql(input, IndentStyle::Spaces(2));
        assert!(formatted.contains("payload->>'title' AS title"));
        assert!(formatted.contains("id::text"));
        assert!(formatted.contains("-- keep comment"));
        assert!(formatted.contains("'it''s ok'"));
        assert!(formatted.contains("status != 'deleted'"));
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(2)), formatted);
    }

    #[test]
    fn supports_selection_scope_and_tab_indent() {
        let full = "-- header\nselect a, b from t;";
        let start = "-- header\n".chars().count();
        let end = full.chars().count();
        let request = FormatRequest {
            text: Arc::from(full),
            language: Language::Sql,
            raw_language_hint: None,
            language_origin: LanguageOrigin::Automatic,
            scope: FormatScope::Selection(start..end),
            selection: CharSelection::new(start, end),
            style: FormatStyle {
                indent: IndentStyle::Tabs,
                line_ending: LineEnding::Lf,
            },
        };
        let outcome = SqlFormatter
            .format(&request, &CancellationToken::default())
            .expect("selection format");
        match outcome {
            FormatOutcome::Changed { edits, .. } => {
                assert_eq!(edits[0].range, start..end);
                assert_eq!(edits[0].replacement, "SELECT\n\ta,\n\tb\nFROM t;");
            }
            FormatOutcome::Unchanged { .. } => panic!("expected selection to format"),
        }
    }

    #[test]
    fn respects_cancellation_token() {
        let cancel = CancellationToken::default();
        cancel.cancel();
        let request = FormatRequest {
            text: Arc::from("select 1;"),
            language: Language::Sql,
            raw_language_hint: None,
            language_origin: LanguageOrigin::Manual,
            scope: FormatScope::WholeBlock,
            selection: CharSelection::caret(0),
            style: FormatStyle::default(),
        };
        assert_eq!(
            SqlFormatter.format(&request, &cancel),
            Err(FormatError::Cancelled)
        );
    }
}
