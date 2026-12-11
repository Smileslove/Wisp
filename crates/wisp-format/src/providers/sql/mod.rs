// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in, zero-dependency SQL formatter provider.

mod formatter;
mod lexer;

use crate::support::run_text_formatter;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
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
        run_text_formatter(ID, request, cancel, true, |input, style, cancel| {
            formatter::format_sql(input, style.indent, cancel)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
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
GROUP BY
  u.id,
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
  id          bigint       PRIMARY KEY,
  title       text         NOT NULL,
  updated_at  timestamptz  DEFAULT now()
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
    fn aligns_create_table_columns_and_preserves_trailing_comments_and_blank_groups() {
        let input = "\
-- 1. 建表
CREATE TABLE sql_types_demo (
    -- 【数值类型】
    id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, -- 大整数
    status_code TINYINT NOT NULL DEFAULT 0, -- 微小整数
    quantity INT, -- 标准整数
    price DECIMAL(10, 2) NOT NULL, -- 定点数

    -- 【字符串类型】
    username VARCHAR(50) NOT NULL, -- 变长字符串
    role ENUM('admin', 'editor', 'viewer') DEFAULT 'viewer', -- 枚举类型
    metadata JSON -- JSON 文档
);

-- 2. 查询
SELECT
    id, -- 主键
    CAST(price AS SIGNED) AS price_int, -- 类型转换
    username
FROM sql_types_demo
WHERE is_active = TRUE;";

        let formatted = run_sql(input, IndentStyle::Spaces(4));
        let expected = "\
-- 1. 建表
CREATE TABLE sql_types_demo (
    -- 【数值类型】
    id           BIGINT UNSIGNED  AUTO_INCREMENT PRIMARY KEY,  -- 大整数
    status_code  TINYINT          NOT NULL DEFAULT 0,  -- 微小整数
    quantity     INT,                                  -- 标准整数
    price        DECIMAL(10, 2)   NOT NULL,            -- 定点数

    -- 【字符串类型】
    username     VARCHAR(50)      NOT NULL,            -- 变长字符串
    role         ENUM('admin', 'editor', 'viewer') DEFAULT 'viewer',  -- 枚举类型
    metadata     JSON                                  -- JSON 文档
);

-- 2. 查询
SELECT
    id, -- 主键
    CAST(price AS SIGNED) AS price_int, -- 类型转换
    username
FROM sql_types_demo
WHERE is_active = TRUE;";

        assert_eq!(formatted, expected);
        // Must be strictly idempotent.
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(4)), formatted);
    }

    #[test]
    fn aligns_create_table_inline_comment_clauses() {
        let input = "\
CREATE TABLE sample_all_data_types (
    id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT COMMENT '主键 ID',
    quantity INT NOT NULL DEFAULT 0 COMMENT '数量',
    rating TINYINT UNSIGNED COMMENT '评分',
    unit_price DECIMAL(10, 2) NOT NULL COMMENT '单价',
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP COMMENT '更新时间',
    metadata JSON COMMENT '扩展 JSON 属性'
);";

        let formatted = run_sql(input, IndentStyle::Spaces(4));
        let comment_columns: Vec<usize> = formatted
            .lines()
            .filter_map(|line| line.find("COMMENT '"))
            .collect();
        assert_eq!(comment_columns.len(), 6);
        assert!(
            comment_columns.windows(2).all(|pair| pair[0] == pair[1]),
            "expected all COMMENT clauses to align at the same column, got:\n{formatted}"
        );
        // Must be strictly idempotent.
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(4)), formatted);
    }

    #[test]
    fn preserves_dot_qualified_keyword_column_names() {
        let input = "select u.key, t.order, a.index, p.offset, t.default from users u join tasks t on t.key = u.key where t.order > 0;";
        let formatted = run_sql(input, IndentStyle::Spaces(2));
        assert!(formatted.contains("u.key,"));
        assert!(formatted.contains("t.order,"));
        assert!(formatted.contains("a.index,"));
        assert!(formatted.contains("p.offset,"));
        assert!(formatted.contains("t.default\n"));
        assert!(formatted.contains("ON t.key = u.key"));
        assert!(formatted.contains("WHERE t.order > 0;"));
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(2)), formatted);
    }

    #[test]
    fn aligns_cjk_defaults_by_display_width_and_uppercases_ddl_keywords() {
        let input = "\
create table orders (
    id bigint unsigned not null auto_increment comment '主键',
    label varchar(32) not null default '默认' comment '标签',
    status enum('待支付', '已支付') not null default '待支付' comment '状态',
    updated_at timestamp default current_timestamp comment '更新时间'
);";
        let formatted = run_sql(input, IndentStyle::Spaces(4));
        assert!(formatted.contains("UNSIGNED"));
        assert!(formatted.contains("AUTO_INCREMENT"));
        assert!(formatted.contains("CURRENT_TIMESTAMP"));
        assert!(formatted.contains("COMMENT '主键'"));

        // Verify monospace visual column of `COMMENT` is identical across ASCII and CJK lines.
        let visual_cols: Vec<usize> = formatted
            .lines()
            .filter_map(|line| {
                let idx = line.find("COMMENT '")?;
                let prefix = &line[..idx];
                let width: usize = prefix
                    .chars()
                    .map(|ch| if ch.is_ascii() { 1 } else { 2 })
                    .sum();
                Some(width)
            })
            .collect();
        assert_eq!(visual_cols.len(), 4);
        assert!(
            visual_cols.windows(2).all(|w| w[0] == w[1]),
            "expected CJK-aware display alignment for COMMENT, got:\n{formatted}"
        );
        assert_eq!(run_sql(&formatted, IndentStyle::Spaces(4)), formatted);
    }

    #[test]
    fn formats_multi_row_values_on_duplicate_key_and_multi_cte() {
        let insert = "insert into stats (k, v) values (1, 'a'), (2, 'b'), (3, 'c') on duplicate key update v = values(v), updated_at = current_timestamp;";
        let formatted_insert = run_sql(insert, IndentStyle::Spaces(2));
        let expected_insert = "\
INSERT INTO stats (k, v)
VALUES
  (1, 'a'),
  (2, 'b'),
  (3, 'c')
ON DUPLICATE KEY UPDATE
  v = VALUES(v),
  updated_at = CURRENT_TIMESTAMP;";
        assert_eq!(formatted_insert, expected_insert);
        assert_eq!(
            run_sql(&formatted_insert, IndentStyle::Spaces(2)),
            formatted_insert
        );

        let single_insert =
            "insert into stats (k, v) values (1, 'a') on duplicate key update v = 'b';";
        let formatted_single = run_sql(single_insert, IndentStyle::Spaces(2));
        let expected_single = "\
INSERT INTO stats (k, v)
VALUES (1, 'a')
ON DUPLICATE KEY UPDATE v = 'b';";
        assert_eq!(formatted_single, expected_single);

        let multi_cte = "with a as (select id from users), b as (select user_id from orders) select a.id from a join b on b.user_id = a.id order by a.id desc, b.user_id asc;";
        let formatted_cte = run_sql(multi_cte, IndentStyle::Spaces(2));
        let expected_cte = "\
WITH a AS (
  SELECT id
  FROM users
),
b AS (
  SELECT user_id
  FROM orders
)
SELECT a.id
FROM a
JOIN b ON b.user_id = a.id
ORDER BY
  a.id DESC,
  b.user_id ASC;";
        assert_eq!(formatted_cte, expected_cte);
        assert_eq!(
            run_sql(&formatted_cte, IndentStyle::Spaces(2)),
            formatted_cte
        );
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
