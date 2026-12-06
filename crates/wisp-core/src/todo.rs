//! Structured temporary todo block model, time-bucket grouping, and serialization.

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Canonical block language identifier for structured temporary todo blocks.
pub const TODO_LANGUAGE_HINT: &str = "todo";

const TODO_SCHEMA_VERSION: u8 = 1;

const fn default_version() -> u8 {
    TODO_SCHEMA_VERSION
}

/// Returns `true` when `language` selects Wisp's structured todo block mode.
pub fn is_todo_language(language: &str) -> bool {
    language.trim().eq_ignore_ascii_case(TODO_LANGUAGE_HINT)
}

/// Creation-date bucket used to classify temporary todo items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TodoTimeBucket {
    /// Created today (local calendar date).
    Today,
    /// Created yesterday (local calendar date).
    Yesterday,
    /// Created before yesterday.
    Earlier,
}

impl TodoTimeBucket {
    /// All buckets in display order.
    pub const ALL: [Self; 3] = [Self::Today, Self::Yesterday, Self::Earlier];

    /// Localized Chinese heading label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Yesterday => "昨天",
            Self::Earlier => "更早",
        }
    }

    /// Classify a creation timestamp relative to `today` in the local timezone.
    pub fn classify(created_at: DateTime<Utc>, today: NaiveDate) -> Self {
        let local_date = created_at.with_timezone(&Local).date_naive();
        Self::classify_date(local_date, today)
    }

    /// Classify a local calendar date relative to `today`.
    pub fn classify_date(item_date: NaiveDate, today: NaiveDate) -> Self {
        if item_date >= today {
            Self::Today
        } else if today
            .pred_opt()
            .is_some_and(|yesterday| item_date == yesterday)
        {
            Self::Yesterday
        } else {
            Self::Earlier
        }
    }
}

/// A single structured task inside a todo block.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoItem {
    /// Stable unique identifier.
    pub id: String,
    /// Single-line task description.
    pub text: String,
    /// Whether this task has been completed.
    #[serde(default)]
    pub done: bool,
    /// UTC timestamp when the task was created (or moved to today).
    pub created_at: DateTime<Utc>,
    /// UTC timestamp when the task was marked completed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<DateTime<Utc>>,
}

impl TodoItem {
    /// Create a new open todo item with the given timestamp.
    pub fn new(text: impl Into<String>, created_at: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            text: normalize_item_text(&text.into()),
            done: false,
            created_at,
            completed_at: None,
        }
    }

    /// Time bucket relative to `today` in the local timezone.
    pub fn bucket(&self, today: NaiveDate) -> TodoTimeBucket {
        TodoTimeBucket::classify(self.created_at, today)
    }

    /// Compact right-aligned time label (`HH:MM` for today/yesterday, `MM-DD` for earlier).
    pub fn time_label(&self, today: NaiveDate) -> String {
        let local = self.created_at.with_timezone(&Local);
        match self.bucket(today) {
            TodoTimeBucket::Today | TodoTimeBucket::Yesterday => local.format("%H:%M").to_string(),
            TodoTimeBucket::Earlier => local.format("%m-%d").to_string(),
        }
    }
}

/// Persisted payload stored inside a `todo` block's `content`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoList {
    /// Storage schema version.
    #[serde(default = "default_version")]
    pub version: u8,
    /// Stored todo items.
    #[serde(default)]
    pub items: Vec<TodoItem>,
}

impl Default for TodoList {
    fn default() -> Self {
        Self {
            version: TODO_SCHEMA_VERSION,
            items: Vec::new(),
        }
    }
}

impl TodoList {
    /// Parse a todo block's persisted content.
    ///
    /// Empty content yields an empty list. Valid JSON payloads deserialize directly;
    /// plain text (for example when converting an existing text/markdown block into a
    /// todo block) falls back to line-by-line parsing.
    pub fn from_storage_str(raw: &str) -> Self {
        Self::from_storage_str_at(raw, Utc::now())
    }

    /// Parse storage content using an explicit fallback timestamp for plain-text lines.
    pub fn from_storage_str_at(raw: &str, fallback_now: DateTime<Utc>) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        if trimmed.starts_with('{') {
            if let Ok(mut parsed) = serde_json::from_str::<Self>(trimmed) {
                parsed.version = TODO_SCHEMA_VERSION;
                for item in &mut parsed.items {
                    if item.id.trim().is_empty() {
                        item.id = Uuid::new_v4().to_string();
                    }
                    item.text = normalize_item_text(&item.text);
                }
                parsed.items.retain(|item| !item.text.is_empty());
                return parsed;
            }
        }
        Self::from_plain_text(raw, fallback_now)
    }

    /// Convert plain text or markdown task lines into a structured [`TodoList`].
    pub fn from_plain_text(raw: &str, now: DateTime<Utc>) -> Self {
        let mut list = Self::default();
        for (index, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with("## ") {
                continue;
            }
            let (done, text) = parse_task_line(trimmed);
            let normalized = normalize_item_text(text);
            if normalized.is_empty() {
                continue;
            }
            // Offset by milliseconds in reverse order so the original top-to-bottom order
            // is preserved under descending `created_at` sorting.
            let created_at = now - chrono::Duration::milliseconds(index as i64);
            list.items.push(TodoItem {
                id: Uuid::new_v4().to_string(),
                text: normalized,
                done,
                created_at,
                completed_at: done.then_some(created_at),
            });
        }
        list
    }

    /// Serialize this todo list for storage in `Block.content`.
    ///
    /// Empty lists serialize to an empty string so newly created todo blocks remain clean.
    pub fn to_storage_string(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Add a new open item if `text` is non-empty after normalization.
    pub fn add_item(&mut self, text: &str, now: DateTime<Utc>) -> Option<String> {
        let normalized = normalize_item_text(text);
        if normalized.is_empty() {
            return None;
        }
        let item = TodoItem::new(normalized, now);
        let id = item.id.clone();
        self.items.push(item);
        Some(id)
    }

    /// Toggle the completion state of `id`.
    pub fn toggle_item(&mut self, id: &str, now: DateTime<Utc>) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.done = !item.done;
        item.completed_at = item.done.then_some(now);
        true
    }

    /// Update an item's text. If the normalized text is empty, removes the item.
    pub fn update_item_text(&mut self, id: &str, text: &str) -> bool {
        let normalized = normalize_item_text(text);
        if normalized.is_empty() {
            return self.delete_item(id);
        }
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        if item.text == normalized {
            return false;
        }
        item.text = normalized;
        true
    }

    /// Delete an item by ID.
    pub fn delete_item(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    /// Move an item into today's bucket by updating its `created_at` timestamp.
    pub fn move_to_today(&mut self, id: &str, now: DateTime<Utc>) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        item.created_at = now;
        true
    }

    /// Append a new item with a local calendar offset (used by deterministic previews/tests).
    pub fn add_item_at_local_offset(
        &mut self,
        text: impl Into<String>,
        days_ago: i64,
        hour: u32,
        minute: u32,
        done: bool,
    ) -> Option<String> {
        let text = normalize_item_text(&text.into());
        if text.is_empty() {
            return None;
        }
        let today = Local::now().date_naive();
        let date = today - chrono::Duration::days(days_ago);
        let naive = date.and_hms_opt(hour.min(23), minute.min(59), 0)?;
        let created_at = Local
            .from_local_datetime(&naive)
            .earliest()
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);
        let mut item = TodoItem::new(text, created_at);
        if done {
            item.done = true;
            item.completed_at = Some(created_at);
        }
        let id = item.id.clone();
        self.items.push(item);
        Some(id)
    }

    /// Remove all completed items and return how many were removed.
    pub fn clear_completed(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|item| !item.done);
        before - self.items.len()
    }

    /// Total count and completed count `(done, total)`.
    pub fn counts(&self) -> (usize, usize) {
        let done = self.items.iter().filter(|item| item.done).count();
        (done, self.items.len())
    }

    /// Return item indices grouped into `[Today, Yesterday, Earlier]`.
    ///
    /// Within each bucket:
    /// - Open items appear first, sorted by `created_at` descending (newest first, right below
    ///   the top input box).
    /// - Completed items sink to the bottom, sorted by `completed_at` (or `created_at`) descending.
    pub fn grouped_indices(&self, today: NaiveDate) -> [Vec<usize>; 3] {
        let mut groups: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (index, item) in self.items.iter().enumerate() {
            let slot = match item.bucket(today) {
                TodoTimeBucket::Today => 0,
                TodoTimeBucket::Yesterday => 1,
                TodoTimeBucket::Earlier => 2,
            };
            groups[slot].push(index);
        }
        for group in &mut groups {
            group.sort_by(|&a, &b| {
                let left = &self.items[a];
                let right = &self.items[b];
                left.done
                    .cmp(&right.done)
                    .then_with(|| {
                        let left_ts = if left.done {
                            left.completed_at.unwrap_or(left.created_at)
                        } else {
                            left.created_at
                        };
                        let right_ts = if right.done {
                            right.completed_at.unwrap_or(right.created_at)
                        } else {
                            right.created_at
                        };
                        right_ts.cmp(&left_ts)
                    })
                    .then_with(|| a.cmp(&b))
            });
        }
        groups
    }

    /// Render the todo list as clean Markdown grouped by Today / Yesterday / Earlier.
    pub fn to_markdown(&self, today: NaiveDate) -> String {
        let groups = self.grouped_indices(today);
        let mut sections = Vec::new();
        for (bucket, indices) in TodoTimeBucket::ALL.into_iter().zip(groups) {
            if indices.is_empty() {
                continue;
            }
            let heading = match bucket {
                TodoTimeBucket::Today => format!("## 今天 · {}", today.format("%m-%d")),
                TodoTimeBucket::Yesterday => today
                    .pred_opt()
                    .map(|d| format!("## 昨天 · {}", d.format("%m-%d")))
                    .unwrap_or_else(|| "## 昨天".to_string()),
                TodoTimeBucket::Earlier => "## 更早".to_string(),
            };
            let mut lines = Vec::with_capacity(indices.len() + 1);
            lines.push(heading);
            for index in indices {
                let item = &self.items[index];
                let mark = if item.done { "x" } else { " " };
                lines.push(format!("- [{mark}] {}", item.text));
            }
            sections.push(lines.join("\n"));
        }
        sections.join("\n\n")
    }

    /// Add a new open item using the current UTC time.
    pub fn add_item_now(&mut self, text: &str) -> Option<String> {
        self.add_item(text, Utc::now())
    }

    /// Toggle the completion state of `id` using the current UTC time.
    pub fn toggle_item_now(&mut self, id: &str) -> bool {
        self.toggle_item(id, Utc::now())
    }

    /// Move an item into today's bucket using the current UTC time.
    pub fn move_to_today_now(&mut self, id: &str) -> bool {
        self.move_to_today(id, Utc::now())
    }

    /// Render the todo list as clean Markdown using the current local calendar date.
    pub fn to_markdown_today(&self) -> String {
        self.to_markdown(Local::now().date_naive())
    }

    /// Return `(today_mm_dd, yesterday_mm_dd)` labels for the current local date.
    pub fn today_and_yesterday_labels() -> (String, String) {
        let today = Local::now().date_naive();
        let today_label = today.format("%m-%d").to_string();
        let yesterday_label = today
            .pred_opt()
            .map(|d| d.format("%m-%d").to_string())
            .unwrap_or_default();
        (today_label, yesterday_label)
    }

    /// Return item indices grouped into `[Today, Yesterday, Earlier]` for the current local date.
    pub fn grouped_indices_today(&self) -> [Vec<usize>; 3] {
        self.grouped_indices(Local::now().date_naive())
    }

    /// Return whether a bucket currently has any open items for the current local date.
    pub fn bucket_has_open_today(&self, bucket: TodoTimeBucket) -> bool {
        let today = Local::now().date_naive();
        self.items
            .iter()
            .any(|item| !item.done && item.bucket(today) == bucket)
    }

    /// Compact right-aligned time label for `item_index` relative to today's local date.
    pub fn item_time_label_today(&self, item_index: usize) -> String {
        let today = Local::now().date_naive();
        self.items
            .get(item_index)
            .map(|item| item.time_label(today))
            .unwrap_or_default()
    }

    /// Plain searchable task lines (excluding JSON keys and metadata).
    pub fn searchable_lines(&self) -> Vec<&str> {
        self.items.iter().map(|item| item.text.as_str()).collect()
    }
}

/// Convert a local calendar date and hour/minute into UTC (helper for tests and callers).
pub fn local_datetime_utc(date: NaiveDate, hour: u32, minute: u32) -> Option<DateTime<Utc>> {
    let naive = date.and_hms_opt(hour, minute, 0)?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
}

fn normalize_item_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_task_line(trimmed: &str) -> (bool, &str) {
    for prefix in ["- [x] ", "- [X] ", "* [x] ", "* [X] ", "[x] ", "[X] "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (true, rest);
        }
    }
    for prefix in ["- [ ] ", "* [ ] ", "[ ] ", "- ", "* "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (false, rest);
        }
    }
    (false, trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn groups_items_by_creation_date_and_sinks_completed_to_bottom() {
        let today = Local::now().date_naive();
        let yesterday = today.pred_opt().expect("yesterday");
        let earlier = yesterday - Duration::days(2);

        let t1 = local_datetime_utc(today, 9, 0).expect("t1");
        let t2 = local_datetime_utc(today, 10, 0).expect("t2");
        let t3 = local_datetime_utc(today, 11, 0).expect("t3");
        let y1 = local_datetime_utc(yesterday, 18, 30).expect("y1");
        let e1 = local_datetime_utc(earlier, 12, 0).expect("e1");

        let mut list = TodoList::default();
        let id1 = list.add_item("早上任务", t1).expect("id1");
        let _id2 = list.add_item("上午任务", t2).expect("id2");
        let id3 = list.add_item("中午任务", t3).expect("id3");
        let _y = list.add_item("昨天任务", y1).expect("y");
        let _e = list.add_item("更早任务", e1).expect("e");

        assert!(list.toggle_item(&id3, t3 + Duration::minutes(5)));

        let [today_ids, yesterday_ids, earlier_ids] = list.grouped_indices(today);
        let today_texts: Vec<&str> = today_ids
            .iter()
            .map(|&idx| list.items[idx].text.as_str())
            .collect();
        // Open items newest-first, completed item sunk to bottom.
        assert_eq!(today_texts, vec!["上午任务", "早上任务", "中午任务"]);
        assert_eq!(yesterday_ids.len(), 1);
        assert_eq!(earlier_ids.len(), 1);

        // Moving yesterday's item to today places it into the Today bucket.
        let y_id = list.items[yesterday_ids[0]].id.clone();
        assert!(list.move_to_today(&y_id, t3 + Duration::minutes(10)));
        let [today_after, yesterday_after, _] = list.grouped_indices(today);
        assert_eq!(today_after.len(), 4);
        assert_eq!(list.items[today_after[0]].text, "昨天任务");
        assert!(yesterday_after.is_empty());

        // Clear completed removes only done items.
        assert_eq!(list.clear_completed(), 1);
        assert!(list.items.iter().all(|item| !item.done));
        assert!(list.items.iter().any(|item| item.id == id1));
    }

    #[test]
    fn storage_roundtrip_and_plain_text_fallback() {
        let now = Utc::now();
        let plain = "## 2026-12-06\n- [ ] 第一项\n- [x] 已完成项\n普通文本行\n";
        let list = TodoList::from_storage_str_at(plain, now);
        assert_eq!(list.items.len(), 3);
        assert!(!list.items[0].done);
        assert_eq!(list.items[0].text, "第一项");
        assert!(list.items[1].done);
        assert_eq!(list.items[1].text, "已完成项");
        assert!(!list.items[2].done);
        assert_eq!(list.items[2].text, "普通文本行");

        let serialized = list.to_storage_string();
        let reparsed = TodoList::from_storage_str(&serialized);
        assert_eq!(reparsed, list);

        assert!(TodoList::from_storage_str("   ").items.is_empty());
        assert_eq!(TodoList::default().to_storage_string(), "");
    }

    #[test]
    fn markdown_export_groups_cleanly() {
        let today = Local::now().date_naive();
        let t1 = local_datetime_utc(today, 9, 0).expect("t1");
        let mut list = TodoList::default();
        let id = list.add_item("测试导出", t1).expect("id");
        list.toggle_item(&id, t1);
        let md = list.to_markdown(today);
        assert!(md.contains("## 今天 · "));
        assert!(md.contains("- [x] 测试导出"));
    }
}
