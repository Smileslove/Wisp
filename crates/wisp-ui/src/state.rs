// SPDX-License-Identifier: GPL-3.0-or-later

//! Retained interaction state for the shell.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::layout::{Layout, ShellMetrics, DEFAULT_SIDEBAR_WIDTH};
use crate::renderer::{
    active_caret_content_rect, document_content_height, draw_shell, DrawOutput, RenderCaches,
};
use crate::theme::{AppearanceMode, ThemeMode};
use crate::{
    font_catalog, DiffPane, EditorOptions, HitRegion, HitTarget, IndentStyle, Rect, SettingsChoice,
    SettingsPage, ThemeMode as PublicThemeMode, TodoAction, TodoBucket, TodoFilter, ToolKind,
    UiModel, UiRenderer, WindowOptions,
};

/// Mouse pointer cursor shape suggested by the shell for a window coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    /// Standard arrow pointer.
    Default,
    /// Text I-beam cursor over editable text areas and text inputs.
    Text,
    /// Pointing hand over interactive buttons, tabs, and menu items.
    Pointer,
    /// Horizontal resize cursor over the sidebar splitter.
    ColResize,
}

/// Sidebar's top-level workspace views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarView {
    /// Flat list of all notes in the application-managed library.
    #[default]
    Notes,
    /// Query field and application-provided matches.
    Search,
    /// Unified developer tools hub (e.g. dual-pane Text Diff).
    Tools,
}

/// Which input field inside a structured todo block currently owns keyboard focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TodoInputTarget {
    /// Fixed top "+ 添加待办..." input bar of a todo block.
    Add {
        /// Stable block ID.
        block_id: String,
        /// Block index within the active document.
        block_index: usize,
    },
    /// Inline editing field for an existing todo item.
    Edit {
        /// Stable block ID.
        block_id: String,
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
}

/// Pending inline delete confirmation inside a structured todo block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingTodoDelete {
    /// Waiting for confirmation to delete a single item.
    Item {
        /// Stable block ID.
        block_id: String,
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Waiting for confirmation to clear all completed items in a block.
    ClearCompleted {
        /// Stable block ID.
        block_id: String,
        /// Block index within the active document.
        block_index: usize,
    },
}

/// Active inline input state for a structured todo block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoInputState {
    /// Target input (top add field or inline item edit).
    pub target: TodoInputTarget,
    /// Current draft text.
    pub text: String,
    /// Whether the entire draft text is selected.
    pub all_selected: bool,
}

/// Where an inline document rename field is currently hosted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameOrigin {
    Sidebar,
    TopTab,
}

/// Active inline note rename state in the sidebar or top tab bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenameState {
    pub(crate) document_index: usize,
    pub(crate) text: String,
    pub(crate) all_selected: bool,
    pub(crate) origin: RenameOrigin,
}

/// Which text input inside the in-block find/replace bar owns keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FindFocus {
    #[default]
    Query,
    Replace,
}

/// State for the floating in-block find and replace bar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FindState {
    pub(crate) open: bool,
    pub(crate) focused: bool,
    pub(crate) show_replace: bool,
    pub(crate) focus: FindFocus,
    pub(crate) query: String,
    pub(crate) replacement: String,
    pub(crate) query_all_selected: bool,
    pub(crate) replace_all_selected: bool,
    pub(crate) case_sensitive: bool,
    pub(crate) match_count: usize,
    pub(crate) current_match: Option<usize>,
}

/// Static setting rows shared by filtering, focus traversal, and painting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingKind {
    Theme,
    AppIcon,
    Sidebar,
    AlwaysOnTop,
    FollowCursorScreen,
    LaunchAtLogin,
    ShowDockIcon,
    AutoCheckUpdates,
    CheckUpdates,
    UiFont,
    UiFontSize,
    EditorFont,
    EditorFontSize,
    EditorLineHeight,
    Indent,
    LineNumbers,
    WordWrap,
    ColorSwatches,
    MarkdownLivePreview,
    BoundaryWhitespace,
    ControlCharacters,
    RainbowBrackets,
    CaretBlink,
}

#[cfg(target_os = "macos")]
pub(crate) const GENERAL_SETTINGS: &[SettingKind] = &[
    SettingKind::AlwaysOnTop,
    SettingKind::FollowCursorScreen,
    SettingKind::LaunchAtLogin,
    SettingKind::ShowDockIcon,
    SettingKind::AutoCheckUpdates,
    SettingKind::CheckUpdates,
];

#[cfg(not(target_os = "macos"))]
pub(crate) const GENERAL_SETTINGS: &[SettingKind] = &[
    SettingKind::AlwaysOnTop,
    SettingKind::FollowCursorScreen,
    SettingKind::LaunchAtLogin,
    SettingKind::AutoCheckUpdates,
    SettingKind::CheckUpdates,
];

impl SettingKind {
    pub(crate) const fn page(self) -> SettingsPage {
        match self {
            Self::AlwaysOnTop
            | Self::FollowCursorScreen
            | Self::LaunchAtLogin
            | Self::ShowDockIcon
            | Self::AutoCheckUpdates
            | Self::CheckUpdates => SettingsPage::General,
            Self::Theme | Self::AppIcon | Self::Sidebar | Self::UiFont | Self::UiFontSize => {
                SettingsPage::Appearance
            }
            Self::EditorFont
            | Self::EditorFontSize
            | Self::EditorLineHeight
            | Self::Indent
            | Self::LineNumbers
            | Self::WordWrap
            | Self::ColorSwatches
            | Self::MarkdownLivePreview
            | Self::BoundaryWhitespace
            | Self::ControlCharacters
            | Self::RainbowBrackets
            | Self::CaretBlink => SettingsPage::Editor,
        }
    }
}

pub(crate) fn text_matches_settings_query(query: &str, fields: &[&str]) -> bool {
    query.split_whitespace().all(|token| {
        let token = token.to_lowercase();
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(&token))
    })
}

pub(crate) fn setting_matches_query(setting: SettingKind, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let fields: &[&str] = match setting {
        SettingKind::Theme => &[
            "外观",
            "主题",
            "模式",
            "跟随系统",
            "浅色",
            "深色",
            "暖纸",
            "薄雾",
            "暖炭",
            "深蓝",
            "system",
            "mode",
            "light",
            "dark",
            "paper",
            "mist",
            "charcoal",
            "slate",
            "theme",
        ],
        SettingKind::Sidebar => &["外观", "侧栏", "显示侧栏", "sidebar"],
        SettingKind::AppIcon => &[
            "外观",
            "图标",
            "应用图标",
            "液态玻璃",
            "墨夜",
            "icon",
            "liquid glass",
            "dock",
        ],
        SettingKind::AlwaysOnTop => &[
            "通用",
            "窗口",
            "始终置顶",
            "置顶",
            "钉住",
            "自动隐藏",
            "失焦",
            "浮窗",
            "全屏",
            "general",
            "always on top",
            "float",
            "pin",
            "hide on blur",
        ],
        SettingKind::FollowCursorScreen => &[
            "通用",
            "窗口",
            "跟随鼠标屏幕",
            "鼠标",
            "多屏",
            "显示器",
            "general",
            "screen",
            "display",
            "follow cursor",
        ],
        SettingKind::LaunchAtLogin => &[
            "通用",
            "窗口",
            "启动",
            "开机自动启动",
            "开机自启",
            "登录启动",
            "自动启动",
            "general",
            "launch",
            "login",
            "autostart",
            "startup",
        ],
        SettingKind::ShowDockIcon => &[
            "通用",
            "窗口",
            "程序坞",
            "dock",
            "图标",
            "显示程序坞图标",
            "显示 dock 图标",
            "cmd+tab",
            "general",
            "icon",
            "switcher",
        ],
        SettingKind::AutoCheckUpdates => &[
            "通用",
            "更新",
            "自动检查更新",
            "版本",
            "update",
            "updates",
            "auto update",
            "general",
        ],
        SettingKind::CheckUpdates => &[
            "通用",
            "更新",
            "检查更新",
            "版本",
            "更新日志",
            "changelog",
            "whats new",
            "release",
            "update",
            "version",
        ],
        SettingKind::UiFont => &["外观", "界面字体", "字体", "interface font", "ui font"],
        SettingKind::UiFontSize => &[
            "外观",
            "界面字号",
            "字体大小",
            "interface size",
            "ui font size",
            "10",
            "24",
        ],
        SettingKind::EditorFont => &[
            "编辑器",
            "正文字体",
            "编辑器字体",
            "editor font",
            "monospace",
            "等宽",
        ],
        SettingKind::EditorFontSize => {
            &["编辑器", "字号", "字体大小", "editor font size", "10", "32"]
        }
        SettingKind::EditorLineHeight => &[
            "编辑器",
            "行高",
            "行距",
            "editor line height",
            "line height",
            "1.2",
            "2.5",
        ],
        SettingKind::Indent => &["编辑器", "缩进", "制表符", "空格", "tab", "spaces"],
        SettingKind::LineNumbers => &["编辑器", "行号", "line numbers", "gutter"],
        SettingKind::WordWrap => &["编辑器", "自动换行", "折行", "换行", "word wrap", "wrap"],
        SettingKind::ColorSwatches => &[
            "编辑器",
            "颜色",
            "色块",
            "颜色预览",
            "color",
            "swatch",
            "hex",
            "rgb",
        ],
        SettingKind::MarkdownLivePreview => &[
            "编辑器",
            "markdown",
            "md",
            "实时预览",
            "预览",
            "表格",
            "live preview",
        ],
        SettingKind::BoundaryWhitespace => &[
            "编辑器",
            "空白",
            "空格",
            "首尾空白",
            "whitespace",
            "trailing",
            "space",
        ],
        SettingKind::ControlCharacters => &[
            "编辑器",
            "控制字符",
            "不可见",
            "零宽",
            "bom",
            "nbsp",
            "zwsp",
            "control",
            "invisible",
        ],
        SettingKind::RainbowBrackets => &[
            "编辑器",
            "彩虹括号",
            "括号",
            "配对",
            "层级",
            "rainbow",
            "brackets",
            "pair",
        ],
        SettingKind::CaretBlink => &["编辑器", "光标", "闪烁", "caret", "blink", "cursor"],
    };
    text_matches_settings_query(query, fields)
}

/// One font choice after applying the picker's query and sort policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FontChoiceItem {
    pub(crate) name: &'static str,
    pub(crate) monospace: bool,
    pub(crate) is_default: bool,
}

fn font_name_matches(choice: SettingsChoice, item: FontChoiceItem, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let default_label = match choice {
        SettingsChoice::EditorFont => "默认 等宽 原始 系统 default monospace editor font",
        SettingsChoice::UiFont => "默认 界面 原始 系统 default interface ui font",
        SettingsChoice::Indent => "",
    };
    if item.is_default {
        text_matches_settings_query(query, &[default_label])
    } else if item.monospace {
        text_matches_settings_query(query, &[item.name, "等宽 monospace"])
    } else {
        text_matches_settings_query(query, &[item.name])
    }
}

/// Return searchable installed fonts. Editor choices place monospaced families
/// first but retain every installed family after them.
pub(crate) fn filtered_font_choices(choice: SettingsChoice, query: &str) -> Vec<FontChoiceItem> {
    if choice == SettingsChoice::Indent {
        return Vec::new();
    }
    let mut values = Vec::new();
    let default = FontChoiceItem {
        name: "",
        monospace: true,
        is_default: true,
    };
    if font_name_matches(choice, default, query) {
        values.push(default);
    }
    let installed = font_catalog().unwrap_or_default();
    let mut append = |monospace: Option<bool>| {
        values.extend(installed.iter().filter_map(|family| {
            if monospace.is_some_and(|expected| family.monospace != expected) {
                return None;
            }
            let item = FontChoiceItem {
                name: family.name,
                monospace: family.monospace,
                is_default: false,
            };
            font_name_matches(choice, item, query).then_some(item)
        }));
    };
    if choice == SettingsChoice::EditorFont {
        append(Some(true));
        append(Some(false));
    } else {
        append(None);
    }
    values
}

/// Grow a settings control from its default-14-pixel geometry without making
/// compact rows too short for the configured interface font.
pub(crate) fn settings_grow(ui_font_size: u32, value: f32) -> f32 {
    let metrics = ShellMetrics::new(ui_font_size);
    let delta = metrics.ui_font_size - 14.0;
    (value + delta).max(metrics.ui_font_size + 4.0)
}

/// Number of complete font rows painted by the picker for a settings card.
/// Keyboard navigation and popup drawing share this calculation.
pub(crate) fn font_picker_visible_rows(card_height: f32, ui_font_size: u32) -> usize {
    let metrics = ShellMetrics::new(ui_font_size);
    let pad = metrics.scale(6.0);
    let search = settings_grow(ui_font_size, 30.0);
    let row = settings_grow(ui_font_size, 30.0);
    let popup_height = (card_height - pad * 2.0).max(search);
    let list_height = (popup_height - pad * 2.0 - search - metrics.scale(4.0)).max(0.0);
    ((list_height / row).floor() as usize).clamp(1, 8)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsFocus {
    Search,
    Page(SettingsPage),
    AppearanceMode(AppearanceMode),
    Theme(PublicThemeMode),
    AppIcon(crate::AppIconStyle),
    Sidebar,
    AlwaysOnTop,
    FollowCursorScreen,
    LaunchAtLogin,
    ShowDockIcon,
    AutoCheckUpdates,
    CheckUpdates,
    UiFont,
    UiFontSizeDecrease,
    UiFontSizeIncrease,
    EditorFont,
    EditorFontSizeDecrease,
    EditorFontSizeIncrease,
    EditorLineHeightDecrease,
    EditorLineHeightIncrease,
    FontChoice(SettingsChoice),
    Indent,
    IndentChoice(IndentStyle),
    LineNumbers,
    WordWrap,
    ColorSwatches,
    MarkdownLivePreview,
    BoundaryWhitespace,
    ControlCharacters,
    RainbowBrackets,
    CaretBlink,
    Close,
}

#[derive(Debug, Clone, Copy, Default)]
struct FocusSnapshot {
    editor: bool,
    search: bool,
}

#[derive(Debug, Clone, Copy)]
struct ChoiceReturn {
    focused: SettingsFocus,
    search_focused: bool,
    query_all_selected: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FontPickerState {
    pub(crate) query: String,
    pub(crate) query_all_selected: bool,
    pub(crate) selected_name: Option<&'static str>,
    preferred_name: Option<&'static str>,
    pub(crate) scroll_row: usize,
    pub(crate) items: Vec<FontChoiceItem>,
    catalog_loaded: bool,
    reconcile_current_when_catalog_ready: bool,
}

/// Modal settings state kept separate from sidebar search and editor focus.
#[derive(Debug, Clone)]
pub(crate) struct SettingsState {
    pub(crate) open: bool,
    pub(crate) selected: SettingsPage,
    pub(crate) query: String,
    pub(crate) query_all_selected: bool,
    pub(crate) search_focused: bool,
    pub(crate) focused: SettingsFocus,
    pub(crate) keyboard: bool,
    pub(crate) scroll_y: f32,
    pub(crate) max_scroll_y: f32,
    pub(crate) choice: Option<SettingsChoice>,
    pub(crate) font_picker: FontPickerState,
    pub(crate) options: EditorOptions,
    pub(crate) window_options: WindowOptions,
    pub(crate) editor_font_family: String,
    pub(crate) ui_font_family: String,
    pub(crate) ui_font_size: u32,
    pub(crate) last_card: Rect,
    pub(crate) last_body: Rect,
    pub(crate) recording_hotkey: bool,
    choice_return: Option<ChoiceReturn>,
    before: FocusSnapshot,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            open: false,
            selected: SettingsPage::General,
            query: String::new(),
            query_all_selected: false,
            search_focused: false,
            focused: SettingsFocus::Page(SettingsPage::General),
            keyboard: false,
            scroll_y: 0.0,
            max_scroll_y: 0.0,
            choice: None,
            font_picker: FontPickerState::default(),
            options: EditorOptions::default(),
            window_options: WindowOptions::default(),
            editor_font_family: String::new(),
            ui_font_family: String::new(),
            ui_font_size: 14,
            last_card: Rect::default(),
            last_body: Rect::default(),
            recording_hotkey: false,
            choice_return: None,
            before: FocusSnapshot::default(),
        }
    }
}

impl SettingsState {
    fn metrics(&self) -> ShellMetrics {
        ShellMetrics::new(self.ui_font_size)
    }

    fn is_font_choice(choice: SettingsChoice) -> bool {
        matches!(choice, SettingsChoice::EditorFont | SettingsChoice::UiFont)
    }

    fn active_font_choice(&self) -> Option<SettingsChoice> {
        self.choice.filter(|choice| Self::is_font_choice(*choice))
    }

    fn current_family(&self, choice: SettingsChoice) -> &str {
        match choice {
            SettingsChoice::EditorFont => &self.editor_font_family,
            SettingsChoice::UiFont => &self.ui_font_family,
            SettingsChoice::Indent => "",
        }
    }

    fn current_static_family(&self, choice: SettingsChoice) -> Option<&'static str> {
        let current = self.current_family(choice).trim();
        if current.is_empty() {
            return Some("");
        }
        let catalog = font_catalog()?;
        Some(
            catalog
                .iter()
                .find(|family| family.name == current)
                .map_or("", |family| family.name),
        )
    }

    fn remember_choice_return(&mut self) {
        if self.choice_return.is_none() {
            self.choice_return = Some(ChoiceReturn {
                focused: self.focused,
                search_focused: self.search_focused,
                query_all_selected: self.query_all_selected,
            });
        }
    }

    fn open_choice(&mut self, choice: SettingsChoice) {
        self.remember_choice_return();
        self.choice = Some(choice);
        self.search_focused = false;
        match choice {
            SettingsChoice::Indent => {
                self.focused = SettingsFocus::IndentChoice(self.options.indent);
            }
            SettingsChoice::EditorFont | SettingsChoice::UiFont => {
                let catalog_loaded = font_catalog().is_some();
                let reconcile_current_when_catalog_ready =
                    !catalog_loaded && !self.current_family(choice).trim().is_empty();
                let current = self.current_static_family(choice);
                self.font_picker = FontPickerState {
                    query: String::new(),
                    query_all_selected: false,
                    selected_name: (!reconcile_current_when_catalog_ready)
                        .then_some(current)
                        .flatten(),
                    preferred_name: current,
                    scroll_row: 0,
                    items: filtered_font_choices(choice, ""),
                    catalog_loaded,
                    reconcile_current_when_catalog_ready,
                };
                self.focused = SettingsFocus::FontChoice(choice);
                if !reconcile_current_when_catalog_ready {
                    self.normalize_font_picker_selection();
                }
            }
        }
    }

    fn close_choice(&mut self) {
        let choice = self.choice.take();
        self.font_picker = FontPickerState::default();
        if let Some(previous) = self.choice_return.take() {
            self.focused = previous.focused;
            self.search_focused = previous.search_focused;
            self.query_all_selected = previous.query_all_selected;
        } else if let Some(choice) = choice {
            self.search_focused = false;
            self.focused = match choice {
                SettingsChoice::Indent => SettingsFocus::Indent,
                SettingsChoice::EditorFont => SettingsFocus::EditorFont,
                SettingsChoice::UiFont => SettingsFocus::UiFont,
            };
        }
    }

    fn picker_visible_rows(&self) -> usize {
        font_picker_visible_rows(self.last_card.h, self.ui_font_size)
    }

    fn normalize_font_picker_selection(&mut self) {
        let Some(choice) = self.active_font_choice() else {
            return;
        };
        let selected_is_visible = self.font_picker.selected_name.is_some_and(|selected| {
            self.font_picker
                .items
                .iter()
                .any(|item| item.name == selected)
        });
        if !selected_is_visible {
            let preferred = self.font_picker.preferred_name.filter(|preferred| {
                self.font_picker
                    .items
                    .iter()
                    .any(|item| item.name == *preferred)
            });
            let current = self.current_static_family(choice).filter(|current| {
                self.font_picker
                    .items
                    .iter()
                    .any(|item| item.name == *current)
            });
            self.font_picker.selected_name = preferred
                .or(current)
                .or_else(|| self.font_picker.items.first().map(|item| item.name));
        }
        self.focused = SettingsFocus::FontChoice(choice);
        self.reveal_font_picker_selection();
    }

    fn rebuild_font_picker_items(&mut self, query_changed: bool) {
        let Some(choice) = self.active_font_choice() else {
            return;
        };
        let items = filtered_font_choices(choice, &self.font_picker.query);
        if query_changed {
            self.font_picker.selected_name = None;
            self.font_picker.scroll_row = 0;
        }
        self.font_picker.items = items;
        self.font_picker.catalog_loaded = font_catalog().is_some();
        self.normalize_font_picker_selection();
    }

    fn refresh_font_picker_catalog(&mut self) {
        let Some(choice) = self.active_font_choice() else {
            return;
        };
        let catalog_loaded = font_catalog().is_some();
        if catalog_loaded == self.font_picker.catalog_loaded {
            return;
        }
        self.font_picker.items = filtered_font_choices(choice, &self.font_picker.query);
        self.font_picker.catalog_loaded = catalog_loaded;
        if catalog_loaded
            && self.font_picker.reconcile_current_when_catalog_ready
            && self.font_picker.query.is_empty()
        {
            self.font_picker.reconcile_current_when_catalog_ready = false;
            let current = self.current_static_family(choice);
            self.font_picker.selected_name = current;
            self.font_picker.preferred_name = current;
        } else if catalog_loaded {
            self.font_picker.reconcile_current_when_catalog_ready = false;
        }
        self.normalize_font_picker_selection();
    }

    fn reveal_font_picker_selection(&mut self) {
        let visible = self.picker_visible_rows();
        let maximum = self.font_picker.items.len().saturating_sub(visible);
        let Some(selected_name) = self.font_picker.selected_name else {
            self.font_picker.scroll_row = self.font_picker.scroll_row.min(maximum);
            return;
        };
        let Some(selected) = self
            .font_picker
            .items
            .iter()
            .position(|item| item.name == selected_name)
        else {
            self.font_picker.scroll_row = self.font_picker.scroll_row.min(maximum);
            return;
        };
        if selected < self.font_picker.scroll_row {
            self.font_picker.scroll_row = selected;
        } else if selected >= self.font_picker.scroll_row.saturating_add(visible) {
            self.font_picker.scroll_row = selected.saturating_add(1).saturating_sub(visible);
        }
        self.font_picker.scroll_row = self.font_picker.scroll_row.min(maximum);
    }

    fn scroll_font_picker(&mut self, delta_y: f32) -> bool {
        if self.active_font_choice().is_none() {
            return false;
        }
        let maximum = self
            .font_picker
            .items
            .len()
            .saturating_sub(self.picker_visible_rows());
        if maximum == 0 || delta_y.abs() <= f32::EPSILON {
            return false;
        }
        let row = settings_grow(self.ui_font_size, 30.0).max(1.0);
        let amount = ((delta_y.abs() / row).ceil() as usize).max(1);
        let next = if delta_y > 0.0 {
            self.font_picker.scroll_row.saturating_sub(amount)
        } else {
            self.font_picker
                .scroll_row
                .saturating_add(amount)
                .min(maximum)
        };
        if next == self.font_picker.scroll_row {
            return false;
        }
        self.font_picker.scroll_row = next;
        true
    }

    fn focusable(&self) -> Vec<SettingsFocus> {
        let mut values = vec![
            SettingsFocus::Search,
            SettingsFocus::Page(SettingsPage::General),
            SettingsFocus::Page(SettingsPage::Appearance),
            SettingsFocus::Page(SettingsPage::Editor),
            SettingsFocus::Page(SettingsPage::Shortcuts),
        ];
        let searching = !self.query.trim().is_empty();
        let visible = |kind: SettingKind| {
            if searching {
                setting_matches_query(kind, &self.query)
            } else {
                kind.page() == self.selected
            }
        };
        if visible(SettingKind::AlwaysOnTop) {
            values.push(SettingsFocus::AlwaysOnTop);
        }
        if visible(SettingKind::FollowCursorScreen) {
            values.push(SettingsFocus::FollowCursorScreen);
        }
        if visible(SettingKind::LaunchAtLogin) {
            values.push(SettingsFocus::LaunchAtLogin);
        }
        #[cfg(target_os = "macos")]
        if visible(SettingKind::ShowDockIcon) {
            values.push(SettingsFocus::ShowDockIcon);
        }
        if visible(SettingKind::AutoCheckUpdates) {
            values.push(SettingsFocus::AutoCheckUpdates);
        }
        if visible(SettingKind::CheckUpdates) {
            values.push(SettingsFocus::CheckUpdates);
        }
        if visible(SettingKind::Theme) {
            values.extend(
                AppearanceMode::ALL
                    .iter()
                    .copied()
                    .map(SettingsFocus::AppearanceMode),
            );
            values.extend(
                PublicThemeMode::ALL
                    .iter()
                    .copied()
                    .map(SettingsFocus::Theme),
            );
        }
        if visible(SettingKind::Sidebar) {
            values.push(SettingsFocus::Sidebar);
        }
        if visible(SettingKind::AppIcon) {
            for style in crate::AppIconStyle::ALL {
                values.push(SettingsFocus::AppIcon(style));
            }
        }
        if visible(SettingKind::UiFont) {
            values.push(SettingsFocus::UiFont);
        }
        if visible(SettingKind::UiFontSize) {
            values.extend([
                SettingsFocus::UiFontSizeDecrease,
                SettingsFocus::UiFontSizeIncrease,
            ]);
        }
        if visible(SettingKind::EditorFont) {
            values.push(SettingsFocus::EditorFont);
        }
        if visible(SettingKind::EditorFontSize) {
            values.extend([
                SettingsFocus::EditorFontSizeDecrease,
                SettingsFocus::EditorFontSizeIncrease,
            ]);
        }
        if visible(SettingKind::EditorLineHeight) {
            values.extend([
                SettingsFocus::EditorLineHeightDecrease,
                SettingsFocus::EditorLineHeightIncrease,
            ]);
        }
        if visible(SettingKind::Indent) {
            values.push(SettingsFocus::Indent);
        }
        if visible(SettingKind::LineNumbers) {
            values.push(SettingsFocus::LineNumbers);
        }
        if visible(SettingKind::WordWrap) {
            values.push(SettingsFocus::WordWrap);
        }
        if visible(SettingKind::ColorSwatches) {
            values.push(SettingsFocus::ColorSwatches);
        }
        if visible(SettingKind::MarkdownLivePreview) {
            values.push(SettingsFocus::MarkdownLivePreview);
        }
        if visible(SettingKind::BoundaryWhitespace) {
            values.push(SettingsFocus::BoundaryWhitespace);
        }
        if visible(SettingKind::ControlCharacters) {
            values.push(SettingsFocus::ControlCharacters);
        }
        if visible(SettingKind::RainbowBrackets) {
            values.push(SettingsFocus::RainbowBrackets);
        }
        if visible(SettingKind::CaretBlink) {
            values.push(SettingsFocus::CaretBlink);
        }
        values.push(SettingsFocus::Close);
        values
    }

    fn action_for_focus(&self) -> Option<HitTarget> {
        let editor_size = self.options.clamped_font_size();
        let line_height = self.options.clamped_line_height_percent();
        let ui_size = self.ui_font_size.clamp(10, 24);
        Some(match self.focused {
            SettingsFocus::Search => HitTarget::FocusSettingsSearch,
            SettingsFocus::Page(page) => HitTarget::SelectSettingsPage(page),
            SettingsFocus::AppearanceMode(mode) => HitTarget::SetAppearanceMode(mode),
            SettingsFocus::Theme(theme) => HitTarget::SetTheme(theme),
            SettingsFocus::Sidebar => HitTarget::ToggleSidebar,
            SettingsFocus::AppIcon(style) => HitTarget::SetAppIcon(style),
            SettingsFocus::AlwaysOnTop => {
                HitTarget::SetAlwaysOnTop(!self.window_options.always_on_top)
            }
            SettingsFocus::FollowCursorScreen => {
                HitTarget::SetFollowCursorScreen(!self.window_options.follow_cursor_screen)
            }
            SettingsFocus::LaunchAtLogin => {
                HitTarget::SetLaunchAtLogin(!self.window_options.launch_at_login)
            }
            SettingsFocus::ShowDockIcon => {
                HitTarget::SetShowDockIcon(!self.window_options.show_dock_icon)
            }
            SettingsFocus::AutoCheckUpdates => {
                HitTarget::SetAutoCheckUpdates(!self.window_options.auto_check_updates)
            }
            SettingsFocus::CheckUpdates => HitTarget::Update(crate::UpdateAction::OpenUpdates),
            SettingsFocus::UiFont => HitTarget::ToggleSettingsChoice(SettingsChoice::UiFont),
            SettingsFocus::UiFontSizeDecrease if ui_size > 10 => {
                HitTarget::SetUiFontSize(ui_size - 1)
            }
            SettingsFocus::UiFontSizeIncrease if ui_size < 24 => {
                HitTarget::SetUiFontSize(ui_size + 1)
            }
            SettingsFocus::UiFontSizeDecrease | SettingsFocus::UiFontSizeIncrease => return None,
            SettingsFocus::EditorFont => {
                HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont)
            }
            SettingsFocus::EditorFontSizeDecrease if editor_size > 10 => {
                HitTarget::SetEditorFontSize(editor_size - 1)
            }
            SettingsFocus::EditorFontSizeIncrease if editor_size < 32 => {
                HitTarget::SetEditorFontSize(editor_size + 1)
            }
            SettingsFocus::EditorFontSizeDecrease | SettingsFocus::EditorFontSizeIncrease => {
                return None
            }
            SettingsFocus::EditorLineHeightDecrease
                if line_height > crate::layout::MIN_LINE_HEIGHT_PERCENT =>
            {
                HitTarget::SetEditorLineHeight(
                    line_height
                        .saturating_sub(crate::layout::LINE_HEIGHT_PERCENT_STEP)
                        .max(crate::layout::MIN_LINE_HEIGHT_PERCENT),
                )
            }
            SettingsFocus::EditorLineHeightIncrease
                if line_height < crate::layout::MAX_LINE_HEIGHT_PERCENT =>
            {
                HitTarget::SetEditorLineHeight(
                    (line_height + crate::layout::LINE_HEIGHT_PERCENT_STEP)
                        .min(crate::layout::MAX_LINE_HEIGHT_PERCENT),
                )
            }
            SettingsFocus::EditorLineHeightDecrease | SettingsFocus::EditorLineHeightIncrease => {
                return None
            }
            SettingsFocus::FontChoice(SettingsChoice::EditorFont) => {
                let family = self.font_picker.selected_name?;
                if !self
                    .font_picker
                    .items
                    .iter()
                    .any(|item| item.name == family)
                {
                    return None;
                }
                HitTarget::SetEditorFontFamily(family)
            }
            SettingsFocus::FontChoice(SettingsChoice::UiFont) => {
                let family = self.font_picker.selected_name?;
                if !self
                    .font_picker
                    .items
                    .iter()
                    .any(|item| item.name == family)
                {
                    return None;
                }
                HitTarget::SetUiFontFamily(family)
            }
            SettingsFocus::FontChoice(SettingsChoice::Indent) => return None,
            SettingsFocus::Indent => HitTarget::ToggleSettingsChoice(SettingsChoice::Indent),
            SettingsFocus::IndentChoice(value) => HitTarget::SetIndent(value),
            SettingsFocus::LineNumbers => {
                HitTarget::SetLineNumbers(!self.options.show_line_numbers)
            }
            SettingsFocus::WordWrap => HitTarget::SetWordWrap(!self.options.word_wrap),
            SettingsFocus::ColorSwatches => {
                HitTarget::SetColorSwatches(!self.options.show_color_swatches)
            }
            SettingsFocus::MarkdownLivePreview => {
                HitTarget::SetMarkdownLivePreview(!self.options.markdown_live_preview)
            }
            SettingsFocus::BoundaryWhitespace => {
                HitTarget::SetBoundaryWhitespace(!self.options.show_boundary_whitespace)
            }
            SettingsFocus::ControlCharacters => {
                HitTarget::SetControlCharacters(!self.options.show_control_characters)
            }
            SettingsFocus::RainbowBrackets => {
                HitTarget::SetRainbowBrackets(!self.options.rainbow_brackets)
            }
            SettingsFocus::CaretBlink => HitTarget::SetCaretBlink(!self.options.caret_blink),
            SettingsFocus::Close => HitTarget::CloseSettings,
        })
    }

    fn focus_for_action(&mut self, action: HitTarget) {
        self.focused = match action {
            HitTarget::FocusSettingsSearch | HitTarget::ClearSettingsSearch
                if self.active_font_choice().is_some() =>
            {
                SettingsFocus::FontChoice(
                    self.active_font_choice().unwrap_or(SettingsChoice::UiFont),
                )
            }
            HitTarget::FocusSettingsSearch | HitTarget::ClearSettingsSearch => {
                SettingsFocus::Search
            }
            HitTarget::SelectSettingsPage(page) => SettingsFocus::Page(page),
            HitTarget::SetAppearanceMode(mode) => SettingsFocus::AppearanceMode(mode),
            HitTarget::SetTheme(theme) => SettingsFocus::Theme(theme),
            HitTarget::ToggleSidebar => SettingsFocus::Sidebar,
            HitTarget::SetAppIcon(style) => SettingsFocus::AppIcon(style),
            HitTarget::SetAlwaysOnTop(_) => SettingsFocus::AlwaysOnTop,
            HitTarget::SetFollowCursorScreen(_) => SettingsFocus::FollowCursorScreen,
            HitTarget::SetLaunchAtLogin(_) => SettingsFocus::LaunchAtLogin,
            HitTarget::SetShowDockIcon(_) => SettingsFocus::ShowDockIcon,
            HitTarget::SetAutoCheckUpdates(_) => SettingsFocus::AutoCheckUpdates,
            HitTarget::Update(_) => SettingsFocus::CheckUpdates,
            HitTarget::ToggleSettingsChoice(SettingsChoice::UiFont) => SettingsFocus::UiFont,
            HitTarget::SetUiFontSize(value) if value < self.ui_font_size.clamp(10, 24) => {
                SettingsFocus::UiFontSizeDecrease
            }
            HitTarget::SetUiFontSize(_) => SettingsFocus::UiFontSizeIncrease,
            HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont) => {
                SettingsFocus::EditorFont
            }
            HitTarget::SetEditorFontSize(value) if value < self.options.clamped_font_size() => {
                SettingsFocus::EditorFontSizeDecrease
            }
            HitTarget::SetEditorFontSize(_) => SettingsFocus::EditorFontSizeIncrease,
            HitTarget::SetEditorLineHeight(value)
                if value < self.options.clamped_line_height_percent() =>
            {
                SettingsFocus::EditorLineHeightDecrease
            }
            HitTarget::SetEditorLineHeight(_) => SettingsFocus::EditorLineHeightIncrease,
            HitTarget::SetEditorFontFamily(family) => {
                self.font_picker.selected_name = Some(family);
                self.font_picker.preferred_name = Some(family);
                SettingsFocus::FontChoice(SettingsChoice::EditorFont)
            }
            HitTarget::SetUiFontFamily(family) => {
                self.font_picker.selected_name = Some(family);
                self.font_picker.preferred_name = Some(family);
                SettingsFocus::FontChoice(SettingsChoice::UiFont)
            }
            HitTarget::ToggleSettingsChoice(SettingsChoice::Indent) => SettingsFocus::Indent,
            HitTarget::SetIndent(value) => SettingsFocus::IndentChoice(value),
            HitTarget::SetLineNumbers(_) => SettingsFocus::LineNumbers,
            HitTarget::SetWordWrap(_) => SettingsFocus::WordWrap,
            HitTarget::SetColorSwatches(_) => SettingsFocus::ColorSwatches,
            HitTarget::SetMarkdownLivePreview(_) => SettingsFocus::MarkdownLivePreview,
            HitTarget::SetBoundaryWhitespace(_) => SettingsFocus::BoundaryWhitespace,
            HitTarget::SetControlCharacters(_) => SettingsFocus::ControlCharacters,
            HitTarget::SetRainbowBrackets(_) => SettingsFocus::RainbowBrackets,
            HitTarget::SetCaretBlink(_) => SettingsFocus::CaretBlink,
            HitTarget::CloseSettings => SettingsFocus::Close,
            _ => return,
        };
    }

    fn focused_setting(&self) -> Option<SettingKind> {
        match self.focused {
            SettingsFocus::AppearanceMode(_) | SettingsFocus::Theme(_) => Some(SettingKind::Theme),
            SettingsFocus::Sidebar => Some(SettingKind::Sidebar),
            SettingsFocus::AppIcon(_) => Some(SettingKind::AppIcon),
            SettingsFocus::AlwaysOnTop => Some(SettingKind::AlwaysOnTop),
            SettingsFocus::FollowCursorScreen => Some(SettingKind::FollowCursorScreen),
            SettingsFocus::LaunchAtLogin => Some(SettingKind::LaunchAtLogin),
            SettingsFocus::ShowDockIcon => Some(SettingKind::ShowDockIcon),
            SettingsFocus::AutoCheckUpdates => Some(SettingKind::AutoCheckUpdates),
            SettingsFocus::CheckUpdates => Some(SettingKind::CheckUpdates),
            SettingsFocus::UiFont => Some(SettingKind::UiFont),
            SettingsFocus::UiFontSizeDecrease | SettingsFocus::UiFontSizeIncrease => {
                Some(SettingKind::UiFontSize)
            }
            SettingsFocus::EditorFont => Some(SettingKind::EditorFont),
            SettingsFocus::EditorFontSizeDecrease | SettingsFocus::EditorFontSizeIncrease => {
                Some(SettingKind::EditorFontSize)
            }
            SettingsFocus::EditorLineHeightDecrease | SettingsFocus::EditorLineHeightIncrease => {
                Some(SettingKind::EditorLineHeight)
            }
            SettingsFocus::FontChoice(SettingsChoice::EditorFont) => Some(SettingKind::EditorFont),
            SettingsFocus::FontChoice(SettingsChoice::UiFont) => Some(SettingKind::UiFont),
            SettingsFocus::FontChoice(SettingsChoice::Indent) => Some(SettingKind::Indent),
            SettingsFocus::Indent | SettingsFocus::IndentChoice(_) => Some(SettingKind::Indent),
            SettingsFocus::LineNumbers => Some(SettingKind::LineNumbers),
            SettingsFocus::WordWrap => Some(SettingKind::WordWrap),
            SettingsFocus::ColorSwatches => Some(SettingKind::ColorSwatches),
            SettingsFocus::MarkdownLivePreview => Some(SettingKind::MarkdownLivePreview),
            SettingsFocus::BoundaryWhitespace => Some(SettingKind::BoundaryWhitespace),
            SettingsFocus::ControlCharacters => Some(SettingKind::ControlCharacters),
            SettingsFocus::RainbowBrackets => Some(SettingKind::RainbowBrackets),
            SettingsFocus::CaretBlink => Some(SettingKind::CaretBlink),
            SettingsFocus::Search | SettingsFocus::Page(_) | SettingsFocus::Close => None,
        }
    }

    /// Content-space top and height of a static setting row. Mirrors the
    /// settings painter constants: 7 top pixels, 26 title, dynamic row height
    /// via [`setting_row_height`], and 16 between searched page groups.
    fn focused_row_content_bounds(&self) -> Option<(f32, f32)> {
        let target = self.focused_setting()?;
        let searching = !self.query.trim().is_empty();
        let pages = [
            (SettingsPage::General, GENERAL_SETTINGS),
            (
                SettingsPage::Appearance,
                &[
                    SettingKind::Theme,
                    SettingKind::Sidebar,
                    SettingKind::UiFont,
                    SettingKind::UiFontSize,
                    SettingKind::AppIcon,
                ][..],
            ),
            (
                SettingsPage::Editor,
                &[
                    SettingKind::EditorFont,
                    SettingKind::EditorFontSize,
                    SettingKind::EditorLineHeight,
                    SettingKind::Indent,
                    SettingKind::LineNumbers,
                    SettingKind::WordWrap,
                    SettingKind::ColorSwatches,
                    SettingKind::MarkdownLivePreview,
                    SettingKind::BoundaryWhitespace,
                    SettingKind::ControlCharacters,
                    SettingKind::RainbowBrackets,
                    SettingKind::CaretBlink,
                ][..],
            ),
        ];
        let metrics = self.metrics();
        let mut y = metrics.scale(7.0);
        for (page, values) in pages {
            if !searching && page != self.selected {
                continue;
            }
            let visible = values
                .iter()
                .copied()
                .filter(|setting| !searching || setting_matches_query(*setting, &self.query))
                .collect::<Vec<_>>();
            if visible.is_empty() {
                continue;
            }
            y += settings_grow(self.ui_font_size, 26.0);
            for setting in visible {
                let height = setting_row_height(setting, self.ui_font_size);
                if setting == target {
                    if setting == SettingKind::Theme {
                        let tm = ThemeRowMetrics::new(self.ui_font_size);
                        let group_h = tm.group_title_h + tm.card_height();
                        return Some(match self.focused {
                            SettingsFocus::AppearanceMode(_) => (y, tm.mode_row_h),
                            SettingsFocus::Theme(theme) if !theme.is_dark() => {
                                (y + tm.mode_row_h + tm.group_gap_top, group_h)
                            }
                            SettingsFocus::Theme(_) => (
                                y + tm.mode_row_h + tm.group_gap_top + group_h + tm.group_gap_mid,
                                group_h,
                            ),
                            _ => (y, height),
                        });
                    }
                    return Some((y, height));
                }
                y += height;
            }
            if searching {
                y += metrics.scale(16.0);
            }
        }
        None
    }

    fn reveal_keyboard_focus(&mut self) -> bool {
        let Some((content_top, row_height)) = self.focused_row_content_bounds() else {
            return false;
        };
        if self.last_body.h <= 0.0 {
            return false;
        }
        let row_top = self.last_body.y + content_top - self.scroll_y;
        let metrics = self.metrics();
        let row_bottom = row_top + row_height;
        let top = self.last_body.y + metrics.scale(4.0);
        let bottom = self.last_body.bottom() - metrics.scale(4.0);
        let mut next = self.scroll_y;
        if row_top < top {
            next -= top - row_top;
        } else if row_bottom > bottom {
            next += row_bottom - bottom;
        }
        let next = next.clamp(0.0, self.max_scroll_y);
        if (next - self.scroll_y).abs() <= f32::EPSILON {
            return false;
        }
        self.scroll_y = next;
        true
    }
}

pub(crate) const THEME_GRID_COLS: usize = 3;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ThemeRowMetrics {
    pub mode_row_h: f32,
    pub group_gap_top: f32,
    pub group_gap_mid: f32,
    pub group_title_h: f32,
    pub card_preview_h: f32,
    pub card_label_gap: f32,
    pub card_label_h: f32,
    pub bottom_pad: f32,
}

impl ThemeRowMetrics {
    pub(crate) fn new(ui_font_size: u32) -> Self {
        let metrics = ShellMetrics::new(ui_font_size);
        Self {
            mode_row_h: settings_grow(ui_font_size, 42.0),
            group_gap_top: metrics.scale(10.0),
            group_gap_mid: metrics.scale(12.0),
            group_title_h: settings_grow(ui_font_size, 22.0),
            card_preview_h: settings_grow(ui_font_size, 64.0),
            card_label_gap: metrics.scale(5.0),
            card_label_h: settings_grow(ui_font_size, 18.0),
            bottom_pad: metrics.scale(10.0),
        }
    }

    pub(crate) fn card_height(self) -> f32 {
        self.card_preview_h + self.card_label_gap + self.card_label_h
    }

    pub(crate) fn total_height(self) -> f32 {
        let card_h = self.card_height();
        self.mode_row_h
            + self.group_gap_top
            + self.group_title_h
            + card_h
            + self.group_gap_mid
            + self.group_title_h
            + card_h
            + self.bottom_pad
    }
}

/// Shared logical row height for both the settings painter and keyboard scroll reveal.
pub(crate) fn setting_row_height(setting: SettingKind, ui_font_size: u32) -> f32 {
    match setting {
        SettingKind::Theme => ThemeRowMetrics::new(ui_font_size).total_height(),
        SettingKind::AppIcon => settings_grow(ui_font_size, 224.0),
        _ => settings_grow(ui_font_size, 54.0),
    }
}

const UNDO_BANNER_DURATION: std::time::Duration = std::time::Duration::from_secs(8);

/// Ephemeral floating banner offering one-click undo after deleting a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UndoBanner {
    pub(crate) message: String,
    pub(crate) expires_at: std::time::Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenMenu {
    Language,
    LineEnding,
    Indent,
    EditorContext {
        x: i32,
        y: i32,
    },
    DiffContext {
        pane: crate::DiffPane,
        x: i32,
        y: i32,
    },
    TabContext {
        document_index: usize,
        x: i32,
        y: i32,
    },
    BlockActions(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LanguageChoice {
    pub(crate) label: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) language: Option<wisp_syntax::Language>,
}

pub(crate) const AUTO_LANGUAGE_HINT: &str = "auto";
pub(crate) const MATH_LANGUAGE_HINT: &str = "math";
pub(crate) const TODO_LANGUAGE_HINT: &str = "todo";

/// Auto, plain text, Math, Todo, and the complete pinned WinC language catalog.
pub(crate) fn language_choices() -> &'static [LanguageChoice] {
    static CHOICES: OnceLock<Vec<LanguageChoice>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        let mut choices = Vec::with_capacity(wisp_syntax::Language::supported().len() + 4);
        choices.push(LanguageChoice {
            label: "Auto",
            hint: AUTO_LANGUAGE_HINT,
            language: None,
        });
        choices.push(LanguageChoice {
            label: wisp_syntax::Language::Text.display_name(),
            hint: wisp_syntax::Language::Text.canonical_id(),
            language: Some(wisp_syntax::Language::Text),
        });
        choices.push(LanguageChoice {
            label: "Math",
            hint: MATH_LANGUAGE_HINT,
            language: None,
        });
        choices.push(LanguageChoice {
            label: "Todo",
            hint: TODO_LANGUAGE_HINT,
            language: None,
        });
        choices.extend(
            wisp_syntax::Language::supported()
                .iter()
                .copied()
                .map(|language| LanguageChoice {
                    label: language.display_name(),
                    hint: language.canonical_id(),
                    language: Some(language),
                }),
        );
        choices
    })
}

pub(crate) fn language_hint_matches(active: &str, candidate: &str) -> bool {
    if active.trim().eq_ignore_ascii_case(MATH_LANGUAGE_HINT)
        && candidate.trim().eq_ignore_ascii_case(MATH_LANGUAGE_HINT)
    {
        return true;
    }
    if active.trim().eq_ignore_ascii_case(TODO_LANGUAGE_HINT)
        && candidate.trim().eq_ignore_ascii_case(TODO_LANGUAGE_HINT)
    {
        return true;
    }
    let active_language = wisp_syntax::Language::from_hint(active);
    active_language != wisp_syntax::Language::Unknown
        && wisp_syntax::Language::from_hint(candidate) == active_language
}

pub(crate) fn filtered_language_choices(query: &str) -> Vec<LanguageChoice> {
    let normalized_query = query.trim().to_ascii_lowercase();
    language_choices()
        .iter()
        .copied()
        .filter(|choice| {
            normalized_query.is_empty()
                || choice
                    .label
                    .to_ascii_lowercase()
                    .contains(&normalized_query)
                || choice.hint.to_ascii_lowercase().contains(&normalized_query)
                || (choice.hint == MATH_LANGUAGE_HINT
                    && ["calc", "calculator", "计算", "算术"]
                        .iter()
                        .any(|alias| alias.contains(&normalized_query)))
                || (choice.hint == TODO_LANGUAGE_HINT
                    && ["todo", "task", "tasks", "checklist", "待办", "清单"]
                        .iter()
                        .any(|alias| alias.contains(&normalized_query)))
                || choice.language.is_some_and(|language| {
                    language
                        .hint_aliases()
                        .iter()
                        .any(|alias| alias.to_ascii_lowercase().contains(&normalized_query))
                })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub(crate) struct LanguageMenuState {
    pub(crate) query: String,
    pub(crate) query_all_selected: bool,
    pub(crate) selected_hint: Option<&'static str>,
    pub(crate) scroll_row: usize,
    pub(crate) visible_rows: usize,
    pub(crate) last_card: Rect,
    before: FocusSnapshot,
}

impl Default for LanguageMenuState {
    fn default() -> Self {
        Self {
            query: String::new(),
            query_all_selected: false,
            selected_hint: None,
            scroll_row: 0,
            visible_rows: 1,
            last_card: Rect::default(),
            before: FocusSnapshot::default(),
        }
    }
}

const DRAG_ANIMATION_SPEED: f32 = 20.0;
const DRAG_ANIMATION_EPSILON: f32 = 0.35;

#[derive(Debug, Clone, Copy)]
struct TabDrag {
    from: usize,
    target: usize,
    start_x: f32,
    start_y: f32,
    current_x: f32,
    current_y: f32,
    started: bool,
}

/// Active IME composition rendered at the editor caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    /// Composition text not yet committed to the editor.
    pub text: String,
    /// Optional byte range supplied by Winit for the IME cursor/selection.
    pub cursor: Option<(usize, usize)>,
}

/// Retained UI state independent of the native event loop.
#[derive(Debug, Clone)]
pub struct ShellState {
    /// Current resolved theme rendered by the shell.
    pub theme: ThemeMode,
    /// User-selected appearance mode (follow system, light, or dark).
    pub appearance_mode: AppearanceMode,
    /// User's preferred light theme used in Light mode or when OS is light.
    pub light_theme: ThemeMode,
    /// User's preferred dark theme used in Dark mode or when OS is dark.
    pub dark_theme: ThemeMode,
    /// Whether the complete sidebar island is visible.
    pub sidebar_visible: bool,
    /// Requested logical sidebar width.
    pub sidebar_width: f32,
    /// Latest logical pointer position, or `None` outside the window.
    pub pointer: Option<(f32, f32)>,
    /// Main block viewport scroll in logical pixels.
    pub scroll_y: f32,
    /// Main block viewport horizontal scroll in logical pixels (used when word wrap is off).
    pub scroll_x: f32,
    /// Sidebar note-list or search scroll in logical pixels.
    pub sidebar_scroll_y: f32,
    /// Whether keyboard input currently belongs to the editor.
    pub editor_focused: bool,
    /// Whether the second-stage `Cmd+A` / `Ctrl+A` whole-note selection is active.
    pub all_blocks_selected: bool,
    /// Whether the blinking caret is in its visible phase.
    pub caret_visible: bool,
    /// Current IME composition, if any.
    pub preedit: Option<Preedit>,
    /// Current sidebar segment.
    pub sidebar_view: SidebarView,
    /// Currently selected built-in tool when `sidebar_view == SidebarView::Tools`.
    pub active_tool: ToolKind,
    /// Active input pane inside the dual-pane Diff tool.
    pub diff_focused_pane: DiffPane,
    /// Active Diff presentation layout (Split vs Unified).
    pub diff_view_mode: crate::DiffViewMode,
    /// Visual comparison mode when images are loaded in the Diff tool.
    pub diff_image_mode: crate::DiffImageMode,
    /// Horizontal curtain slider ratio (`0.02..=0.98`) in image slider mode.
    pub diff_image_slider: f32,
    diff_image_canvas_rect: Rect,
    diff_image_slider_dragging: bool,
    /// Whether long lines in the Diff tool wrap softly within each pane.
    pub diff_word_wrap: bool,
    /// Split ratio (0.2..=0.8) for the side-by-side Diff divider.
    pub diff_split_ratio: f32,
    /// Whether the inline Diff syntax language picker popup is open.
    pub diff_lang_menu_open: bool,
    /// Whether the in-Diff find bar (`⌘F`) is open.
    pub diff_find_open: bool,
    /// Whether keyboard/IME focus is currently in the in-Diff find input.
    pub diff_find_focused: bool,
    /// Active find query string for the Diff tool.
    pub diff_find_query: String,
    /// Zero-based index of the active highlighted find match in the Diff tool.
    pub diff_find_match_index: usize,
    /// Total find matches counted in the last drawn Diff frame.
    pub diff_find_match_count: usize,
    diff_find_reveal: bool,
    diff_splitter_rect: Rect,
    diff_body_rect: Rect,
    diff_splitter_dragging: bool,
    diff_splitter_last_click: Option<std::time::Instant>,
    /// Whether a dragged OS file is currently hovering over the window for Diff drop.
    pub diff_drop_hover: bool,
    /// Vertical scroll offset inside the active Tools workspace.
    pub tool_scroll_y: f32,
    max_tool_scroll_y: f32,
    /// Horizontal scroll offset inside the active Tools workspace (used when Diff word wrap is off).
    pub tool_scroll_x: f32,
    max_tool_scroll_x: f32,
    diff_reveal_hunk: bool,
    /// Vertical scroll offset inside the update / What's New modal.
    pub update_scroll_y: f32,
    max_update_scroll_y: f32,
    update_modal_open: bool,
    /// Search query edited by keyboard and IME routing in the application.
    pub search_query: String,
    /// Whether keyboard/IME input currently belongs to the search field.
    pub search_focused: bool,
    search_all_selected: bool,
    pub(crate) renaming_document: Option<RenameState>,
    pub(crate) pending_delete_document: Option<usize>,
    pub(crate) undo_banner: Option<UndoBanner>,
    hits: Vec<HitRegion>,
    tab_slots: Vec<(Rect, usize)>,
    tab_drag: Option<TabDrag>,
    tab_drag_offsets: HashMap<usize, f32>,
    sidebar_slots: Vec<(Rect, usize)>,
    sidebar_drag: Option<TabDrag>,
    sidebar_drag_offsets: HashMap<usize, f32>,
    pub(crate) open_menu: Option<OpenMenu>,
    pub(crate) language_menu: LanguageMenuState,
    overlay_hit_start: usize,
    pub(crate) render_caches: RefCell<RenderCaches>,
    max_scroll_y: f32,
    max_scroll_x: f32,
    max_sidebar_scroll_y: f32,
    last_tree: Rect,
    last_top_bar: Rect,
    last_editor_viewport: Rect,
    last_text_clip: Rect,
    last_sidebar_splitter: Rect,
    last_line_height: f32,
    caret_rect: Option<Rect>,
    reveal_caret: bool,
    pub(crate) settings: SettingsState,
    pub(crate) find: FindState,
    collapsed_blocks: HashSet<String>,
    markdown_live_preview_default: bool,
    markdown_mode_overrides: HashMap<String, bool>,
    markdown_locked_blocks: HashSet<String>,
    copied_code_block: Option<(usize, usize, Instant)>,
    doc_scroll_positions: HashMap<String, f32>,
    todo_filters: HashMap<String, TodoFilter>,
    todo_bucket_overrides: HashMap<(String, TodoBucket), bool>,
    pub(crate) todo_input: Option<TodoInputState>,
    pub(crate) pending_todo_delete: Option<PendingTodoDelete>,
    pub(crate) color_picker: Option<crate::components::color_picker::ColorPickerState>,
    search_history: Vec<String>,
    search_history_idx: Option<usize>,
    search_history_draft: String,
    find_history_idx: Option<usize>,
    find_history_draft: String,
}

impl ShellState {
    /// Construct initialized UI state without exposing internal hit caches.
    pub fn new(theme: ThemeMode) -> Self {
        let light_theme = if theme.is_dark() {
            ThemeMode::Light
        } else {
            theme
        };
        let dark_theme = if theme.is_dark() {
            theme
        } else {
            ThemeMode::Dark
        };
        Self {
            theme,
            appearance_mode: AppearanceMode::System,
            light_theme,
            dark_theme,
            sidebar_visible: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            pointer: None,
            scroll_y: 0.0,
            scroll_x: 0.0,
            sidebar_scroll_y: 0.0,
            editor_focused: true,
            all_blocks_selected: false,
            caret_visible: true,
            preedit: None,
            sidebar_view: SidebarView::Notes,
            active_tool: ToolKind::Diff,
            diff_focused_pane: DiffPane::Left,
            diff_view_mode: crate::DiffViewMode::Split,
            diff_image_mode: crate::DiffImageMode::SideBySide,
            diff_image_slider: 0.5,
            diff_image_canvas_rect: Rect::default(),
            diff_image_slider_dragging: false,
            diff_word_wrap: true,
            diff_split_ratio: 0.5,
            diff_lang_menu_open: false,
            diff_find_open: false,
            diff_find_focused: false,
            diff_find_query: String::new(),
            diff_find_match_index: 0,
            diff_find_match_count: 0,
            diff_find_reveal: false,
            diff_splitter_rect: Rect::default(),
            diff_body_rect: Rect::default(),
            diff_splitter_dragging: false,
            diff_splitter_last_click: None,
            diff_drop_hover: false,
            tool_scroll_y: 0.0,
            max_tool_scroll_y: 0.0,
            tool_scroll_x: 0.0,
            max_tool_scroll_x: 0.0,
            diff_reveal_hunk: false,
            update_scroll_y: 0.0,
            max_update_scroll_y: 0.0,
            update_modal_open: false,
            search_query: String::new(),
            search_focused: false,
            search_all_selected: false,
            renaming_document: None,
            pending_delete_document: None,
            undo_banner: None,
            hits: Vec::new(),
            tab_slots: Vec::new(),
            tab_drag: None,
            tab_drag_offsets: HashMap::new(),
            sidebar_slots: Vec::new(),
            sidebar_drag: None,
            sidebar_drag_offsets: HashMap::new(),
            open_menu: None,
            language_menu: LanguageMenuState::default(),
            overlay_hit_start: 0,
            render_caches: RefCell::new(RenderCaches::default()),
            max_scroll_y: 0.0,
            max_scroll_x: 0.0,
            max_sidebar_scroll_y: 0.0,
            last_tree: Rect::default(),
            last_top_bar: Rect::default(),
            last_editor_viewport: Rect::default(),
            last_text_clip: Rect::default(),
            last_sidebar_splitter: Rect::default(),
            last_line_height: 22.0,
            caret_rect: None,
            reveal_caret: false,
            settings: SettingsState::default(),
            find: FindState::default(),
            collapsed_blocks: HashSet::new(),
            markdown_live_preview_default: true,
            markdown_mode_overrides: HashMap::new(),
            markdown_locked_blocks: HashSet::new(),
            copied_code_block: None,
            doc_scroll_positions: HashMap::new(),
            todo_filters: HashMap::new(),
            todo_bucket_overrides: HashMap::new(),
            todo_input: None,
            pending_todo_delete: None,
            color_picker: None,
            search_history: Vec::new(),
            search_history_idx: None,
            search_history_draft: String::new(),
            find_history_idx: None,
            find_history_draft: String::new(),
        }
    }

    /// Compute the current logical layout.
    pub fn layout(&self, width: f32, height: f32) -> Layout {
        Layout::with_ui_font_size(
            width,
            height,
            self.sidebar_visible,
            self.sidebar_width,
            self.settings.ui_font_size,
        )
    }

    /// Update the pointer and return whether hover or drag visuals changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let prev = self.pointer;
        let next = Some((x, y));
        let pointer_changed = prev != next;
        self.pointer = next;

        if self.settings.open {
            let drag_changed = self.tab_drag.take().is_some()
                | self.sidebar_drag.take().is_some()
                | std::mem::take(&mut self.diff_splitter_dragging)
                | std::mem::take(&mut self.diff_image_slider_dragging);
            let hover_changed = self.hover_visual_changed(prev, next);
            return hover_changed || drag_changed;
        }
        if self.diff_image_slider_dragging && self.diff_image_canvas_rect.w > 20.0 {
            let next_ratio = ((x - self.diff_image_canvas_rect.x) / self.diff_image_canvas_rect.w)
                .clamp(0.02, 0.98);
            if (next_ratio - self.diff_image_slider).abs() > 0.001 {
                self.diff_image_slider = next_ratio;
                return true;
            }
            return false;
        }
        if self.diff_splitter_dragging && self.diff_body_rect.w > 20.0 {
            let next_ratio = ((x - self.diff_body_rect.x) / self.diff_body_rect.w).clamp(0.2, 0.8);
            if (next_ratio - self.diff_split_ratio).abs() > 0.001 {
                self.diff_split_ratio = next_ratio;
                return true;
            }
            return false;
        }

        let target = self
            .closest_tab(x)
            .map(|(_, document_index)| document_index);
        let sidebar_target = self
            .closest_sidebar_slot(y)
            .map(|(_, document_index)| document_index);
        let mut drag_changed = false;
        if let Some(drag) = &mut self.tab_drag {
            let started =
                drag.started || (x - drag.start_x).abs().max((y - drag.start_y).abs()) >= 4.0;
            if drag.started != started {
                drag.started = started;
                drag_changed = true;
            }
            if started {
                if (drag.current_x - x).abs() > f32::EPSILON
                    || (drag.current_y - y).abs() > f32::EPSILON
                {
                    drag.current_x = x;
                    drag.current_y = y;
                    drag_changed = true;
                }
                if let Some(target) = target {
                    if drag.target != target {
                        drag.target = target;
                        drag_changed = true;
                    }
                }
            }
        }
        if let Some(drag) = &mut self.sidebar_drag {
            let started =
                drag.started || (x - drag.start_x).abs().max((y - drag.start_y).abs()) >= 4.0;
            if drag.started != started {
                drag.started = started;
                drag_changed = true;
            }
            if started {
                if (drag.current_x - x).abs() > f32::EPSILON
                    || (drag.current_y - y).abs() > f32::EPSILON
                {
                    drag.current_x = x;
                    drag.current_y = y;
                    drag_changed = true;
                }
                if let Some(target) = sidebar_target {
                    if drag.target != target {
                        drag.target = target;
                        drag_changed = true;
                    }
                }
            }
        }
        if drag_changed {
            self.ensure_drag_animation_entries();
            return true;
        }
        if !pointer_changed {
            return false;
        }
        if self.color_picker.is_some() {
            return true;
        }
        self.hover_visual_changed(prev, next)
    }

    fn hover_visual_changed(&self, prev: Option<(f32, f32)>, next: Option<(f32, f32)>) -> bool {
        let resolve = |pt: Option<(f32, f32)>| -> Option<&HitTarget> {
            let (x, y) = pt?;
            let target = self
                .hits
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(x, y))
                .map(|(_, action)| action)?;
            // Moving across plain text characters does not change hover visuals.
            match target {
                HitTarget::EditorPosition { .. } | HitTarget::DiffPosition { .. } => None,
                other => Some(other),
            }
        };
        resolve(prev) != resolve(next)
    }

    /// Clear the pointer when it leaves the window.
    pub fn pointer_left(&mut self) -> bool {
        let mut changed = self.pointer.take().is_some();
        if let Some(drag) = self.tab_drag.take() {
            if drag.started {
                self.seed_tab_drop_settle(drag, false);
            }
            changed = true;
        }
        if let Some(drag) = self.sidebar_drag.take() {
            if drag.started {
                self.seed_sidebar_drop_settle(drag, false);
            }
            changed = true;
        }
        if std::mem::take(&mut self.diff_splitter_dragging)
            | std::mem::take(&mut self.diff_image_slider_dragging)
        {
            changed = true;
        }
        changed
    }

    /// Scroll the region under the pointer.
    ///
    /// Pass Winit's raw logical Y delta: positive values scroll toward the
    /// beginning, so this method subtracts the delta. Returns whether the
    /// retained scroll position changed.
    pub fn wheel(&mut self, delta_y: f32) -> bool {
        if self.settings.open {
            if self.settings.active_font_choice().is_some() {
                let over_card = self
                    .pointer
                    .is_some_and(|(x, y)| self.settings.last_card.contains(x, y));
                return over_card && self.settings.scroll_font_picker(delta_y);
            }
            if self.settings.choice.is_some() {
                return false;
            }
            let over_body = self
                .pointer
                .is_some_and(|(x, y)| self.settings.last_body.contains(x, y));
            if !over_body {
                return false;
            }
            let next = (self.settings.scroll_y - delta_y).clamp(0.0, self.settings.max_scroll_y);
            if (next - self.settings.scroll_y).abs() <= f32::EPSILON {
                return false;
            }
            self.settings.scroll_y = next;
            return true;
        }
        if self.update_modal_open {
            let next = (self.update_scroll_y - delta_y).clamp(0.0, self.max_update_scroll_y);
            if (next - self.update_scroll_y).abs() <= f32::EPSILON {
                return false;
            }
            self.update_scroll_y = next;
            return true;
        }
        if self.language_menu_is_open() {
            let over_card = self
                .pointer
                .is_some_and(|(x, y)| self.language_menu.last_card.contains(x, y));
            return over_card && self.scroll_language_menu(delta_y);
        }
        let sidebar = self
            .pointer
            .is_some_and(|(x, y)| self.last_tree.contains(x, y));
        let (scroll, maximum) = if sidebar {
            (&mut self.sidebar_scroll_y, self.max_sidebar_scroll_y)
        } else if self.sidebar_view == SidebarView::Tools {
            (&mut self.tool_scroll_y, self.max_tool_scroll_y)
        } else {
            (&mut self.scroll_y, self.max_scroll_y)
        };
        let next = (*scroll - delta_y).clamp(0.0, maximum);
        if (next - *scroll).abs() <= f32::EPSILON {
            return false;
        }
        *scroll = next;
        true
    }

    /// Scroll the main block viewport or active tool horizontally when word wrap is off.
    pub fn scroll_horizontal(&mut self, delta_x: f32) -> bool {
        if self.settings.open || self.update_modal_open || self.language_menu_is_open() {
            return false;
        }
        let sidebar = self
            .pointer
            .is_some_and(|(x, y)| self.last_tree.contains(x, y));
        if sidebar {
            return false;
        }
        let (scroll, maximum) = if self.sidebar_view == SidebarView::Tools {
            (&mut self.tool_scroll_x, self.max_tool_scroll_x)
        } else {
            (&mut self.scroll_x, self.max_scroll_x)
        };
        if maximum <= 0.0 {
            return false;
        }
        let next = (*scroll - delta_x).clamp(0.0, maximum);
        if (next - *scroll).abs() <= f32::EPSILON {
            return false;
        }
        *scroll = next;
        true
    }

    /// Ask the next frame to scroll the active Diff hunk into view using exact visual row offsets.
    pub fn request_diff_reveal_hunk(&mut self) {
        self.diff_reveal_hunk = true;
    }

    /// Open and focus the in-Diff find bar.
    pub fn open_diff_find(&mut self) {
        self.diff_find_open = true;
        self.diff_find_focused = true;
        self.diff_lang_menu_open = false;
        self.search_focused = false;
        self.editor_focused = false;
        self.diff_find_reveal = true;
    }

    /// Close the in-Diff find bar and return focus to the Diff panes.
    pub fn close_diff_find(&mut self) {
        self.diff_find_open = false;
        self.diff_find_focused = false;
    }

    /// Step the active in-Diff find match forward (`> 0`) or backward (`< 0`).
    pub fn step_diff_find(&mut self, delta: isize) {
        if self.diff_find_match_count == 0 {
            self.diff_find_match_index = 0;
            return;
        }
        let total = self.diff_find_match_count as isize;
        let current = (self.diff_find_match_index % self.diff_find_match_count) as isize;
        self.diff_find_match_index = (current + delta).rem_euclid(total) as usize;
        self.diff_find_reveal = true;
    }

    /// Insert text into the in-Diff find query.
    pub fn diff_find_insert(&mut self, text: &str) {
        self.diff_find_query.push_str(text);
        self.diff_find_match_index = 0;
        self.diff_find_reveal = true;
    }

    /// Delete the last character from the in-Diff find query.
    pub fn diff_find_backspace(&mut self) -> bool {
        let changed = self.diff_find_query.pop().is_some();
        if changed {
            self.diff_find_match_index = 0;
            self.diff_find_reveal = true;
        }
        changed
    }

    /// Resolve a pointer press into a semantic application action.
    pub fn pointer_down(&mut self, x: f32, y: f32) -> Option<HitTarget> {
        self.pointer = Some((x, y));
        let hit = self
            .hits
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (rect, _))| rect.contains(x, y));
        let action = hit.map(|(_, (_, target))| *target);

        if self.settings.open {
            self.tab_drag = None;
            self.sidebar_drag = None;
            if self.settings.last_card.w <= 0.0 || self.settings.last_card.h <= 0.0 {
                return None;
            }
            if let Some(choice) = self.settings.choice {
                let stays_in_choice = matches!(
                    action,
                    Some(HitTarget::ToggleSettingsChoice(candidate)) if candidate == choice
                ) || matches!(
                    action,
                    Some(
                        HitTarget::SetIndent(_)
                            | HitTarget::SetEditorFontFamily(_)
                            | HitTarget::SetUiFontFamily(_)
                            | HitTarget::FocusSettingsSearch
                            | HitTarget::ClearSettingsSearch
                    )
                );
                if !stays_in_choice {
                    return Some(HitTarget::ToggleSettingsChoice(choice));
                }
            }
            if let Some(action) = action {
                if matches!(action, HitTarget::ToggleSettingsChoice(_))
                    && self.settings.choice.is_none()
                {
                    self.settings.remember_choice_return();
                }
                self.settings.keyboard = false;
                self.settings.focus_for_action(action);
                if matches!(action, HitTarget::SetIndent(_)) {
                    self.settings.choice = None;
                    self.settings.choice_return = None;
                    self.settings.focused = SettingsFocus::Indent;
                }
                if matches!(
                    action,
                    HitTarget::SetEditorFontFamily(_) | HitTarget::SetUiFontFamily(_)
                ) {
                    self.settings.close_choice();
                    self.clear_preedit();
                    return Some(action);
                }
                if !matches!(
                    action,
                    HitTarget::FocusSettingsSearch
                        | HitTarget::ClearSettingsSearch
                        | HitTarget::ToggleSettingsChoice(_)
                ) {
                    self.settings.search_focused = false;
                    self.settings.query_all_selected = false;
                    self.clear_preedit();
                } else if self.settings.active_font_choice().is_none()
                    && !matches!(action, HitTarget::ToggleSettingsChoice(_))
                {
                    self.settings.search_focused = true;
                }
                return Some(action);
            }
            return (!self.settings.last_card.contains(x, y)).then_some(HitTarget::CloseSettings);
        }

        let action_stays_in_open_menu = match self.open_menu {
            Some(_) => action.is_some_and(is_overlay_action),
            None => true,
        };

        if !action_stays_in_open_menu {
            self.close_open_menu();
            return None;
        }

        if let Some(HitTarget::SelectDocument(document_index)) = action {
            if self
                .tab_slots
                .iter()
                .any(|(rect, index)| *index == document_index && rect.contains(x, y))
            {
                self.tab_drag = Some(TabDrag {
                    from: document_index,
                    target: document_index,
                    start_x: x,
                    start_y: y,
                    current_x: x,
                    current_y: y,
                    started: false,
                });
                self.sidebar_drag = None;
            } else if self
                .sidebar_slots
                .iter()
                .any(|(rect, index)| *index == document_index && rect.contains(x, y))
            {
                self.sidebar_drag = Some(TabDrag {
                    from: document_index,
                    target: document_index,
                    start_x: x,
                    start_y: y,
                    current_x: x,
                    current_y: y,
                    started: false,
                });
                self.tab_drag = None;
            } else {
                self.tab_drag = None;
                self.sidebar_drag = None;
            }
        } else {
            self.tab_drag = None;
            self.sidebar_drag = None;
        }

        if self.diff_lang_menu_open
            && !matches!(
                action,
                Some(HitTarget::DiffToggleLanguageMenu | HitTarget::DiffSelectLanguage(_))
            )
        {
            self.diff_lang_menu_open = false;
        }
        if !self.settings.open
            && self.open_menu.is_none()
            && self.sidebar_view == SidebarView::Tools
            && self.active_tool == ToolKind::Diff
            && self.diff_image_mode == crate::DiffImageMode::Slider
            && self.diff_image_canvas_rect.w > 20.0
            && self.diff_image_canvas_rect.contains(x, y)
        {
            self.diff_image_slider = ((x - self.diff_image_canvas_rect.x)
                / self.diff_image_canvas_rect.w)
                .clamp(0.02, 0.98);
            self.diff_image_slider_dragging = true;
            return None;
        }
        if !self.settings.open
            && self.open_menu.is_none()
            && self.sidebar_view == SidebarView::Tools
            && self.active_tool == ToolKind::Diff
            && self.diff_view_mode == crate::DiffViewMode::Split
            && !matches!(action, Some(HitTarget::DiffApplyHunk { .. }))
            && self.diff_splitter_rect.contains(x, y)
        {
            let now = std::time::Instant::now();
            if self
                .diff_splitter_last_click
                .is_some_and(|prev| now.duration_since(prev).as_millis() <= 350)
            {
                self.diff_split_ratio = 0.5;
                self.diff_splitter_last_click = None;
                self.diff_splitter_dragging = false;
            } else {
                self.diff_splitter_last_click = Some(now);
                self.diff_splitter_dragging = true;
            }
            return None;
        }
        if action.is_some_and(is_editor_action) {
            self.editor_focused = true;
            self.search_focused = false;
            self.search_all_selected = false;
        }
        if action.is_some_and(is_menu_selection) {
            self.close_open_menu();
        }
        action
    }

    /// Finish a possible tab or sidebar drag and return a stable workspace-index action.
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Option<HitTarget> {
        let _ = self.pointer_moved(x, y);
        self.diff_splitter_dragging = false;
        self.diff_image_slider_dragging = false;
        if self.settings.open {
            self.tab_drag = None;
            self.sidebar_drag = None;
            return None;
        }
        if let Some(drag) = self.tab_drag.take() {
            let reordered = drag.started && drag.from != drag.target;
            if drag.started {
                self.seed_tab_drop_settle(drag, reordered);
            }
            return reordered.then_some(HitTarget::ReorderDocument {
                from: drag.from,
                to: drag.target,
            });
        }
        if let Some(drag) = self.sidebar_drag.take() {
            let reordered = drag.started && drag.from != drag.target;
            if drag.started {
                self.seed_sidebar_drop_settle(drag, reordered);
            }
            return reordered.then_some(HitTarget::ReorderSidebarDocument {
                from: drag.from,
                to: drag.target,
            });
        }
        None
    }

    /// Apply an action fully owned by the shell.
    ///
    /// Returns `true` for consumed local actions. Domain actions are left for
    /// the integration layer and return `false`.
    pub fn apply_local(&mut self, action: HitTarget) -> bool {
        match action {
            HitTarget::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
                true
            }
            HitTarget::ToggleTheme => {
                self.theme.toggle();
                true
            }
            HitTarget::ToggleSettingsMenu => {
                if self.settings.open {
                    self.close_settings();
                } else {
                    self.open_settings();
                }
                true
            }
            HitTarget::CloseSettings => {
                self.close_settings();
                true
            }
            HitTarget::SelectSettingsPage(page) => {
                if self.settings.open {
                    self.settings.close_choice();
                    self.settings.selected = page;
                    self.settings.recording_hotkey = false;
                    self.settings.query.clear();
                    self.settings.query_all_selected = false;
                    self.settings.focused = SettingsFocus::Page(page);
                    self.settings.search_focused = false;
                    self.settings.scroll_y = 0.0;
                    self.clear_preedit();
                }
                true
            }
            HitTarget::FocusSettingsSearch => {
                if self.settings.open {
                    if let Some(choice) = self.settings.active_font_choice() {
                        self.settings.focused = SettingsFocus::FontChoice(choice);
                        self.settings.font_picker.query_all_selected = false;
                    } else {
                        self.settings.search_focused = true;
                        self.settings.recording_hotkey = false;
                        self.settings.focused = SettingsFocus::Search;
                        self.settings.query_all_selected = false;
                        self.settings.close_choice();
                    }
                    self.clear_preedit();
                }
                true
            }
            HitTarget::ClearSettingsSearch => {
                self.settings_clear_search();
                true
            }
            HitTarget::ToggleSettingsChoice(choice) => {
                if self.settings.open {
                    if self.settings.choice == Some(choice) {
                        self.settings.close_choice();
                    } else {
                        if self.settings.choice.is_some() {
                            self.settings.close_choice();
                        }
                        self.settings.open_choice(choice);
                    }
                    self.clear_preedit();
                }
                true
            }
            HitTarget::SetEditorFontFamily(_) | HitTarget::SetUiFontFamily(_) => {
                self.settings.close_choice();
                self.clear_preedit();
                false
            }
            HitTarget::DismissUndoBanner => {
                self.dismiss_undo_banner();
                true
            }
            HitTarget::ShowNotes => {
                self.close_open_menu();
                self.sidebar_view = SidebarView::Notes;
                self.search_focused = false;
                self.search_all_selected = false;
                self.clear_preedit();
                true
            }
            HitTarget::ShowSearch => {
                self.focus_search();
                true
            }
            HitTarget::ShowTools => {
                self.close_open_menu();
                self.cancel_rename_document();
                self.pending_delete_document = None;
                self.sidebar_view = SidebarView::Tools;
                self.sidebar_scroll_y = 0.0;
                self.search_focused = false;
                self.editor_focused = false;
                self.find.focused = false;
                self.clear_preedit();
                true
            }
            HitTarget::SelectTool(tool) => {
                self.active_tool = tool;
                self.sidebar_view = SidebarView::Tools;
                self.tool_scroll_y = 0.0;
                self.tool_scroll_x = 0.0;
                self.search_focused = false;
                self.editor_focused = false;
                self.clear_preedit();
                true
            }
            HitTarget::DiffFocusPane(pane)
            | HitTarget::DiffPosition { pane, .. }
            | HitTarget::DiffGutter { pane, .. } => {
                self.diff_focused_pane = pane;
                self.diff_find_focused = false;
                self.diff_lang_menu_open = false;
                self.search_focused = false;
                self.editor_focused = false;
                true
            }
            HitTarget::DiffToggleViewMode => {
                self.diff_view_mode = match self.diff_view_mode {
                    crate::DiffViewMode::Split => crate::DiffViewMode::Unified,
                    crate::DiffViewMode::Unified => crate::DiffViewMode::Split,
                };
                self.tool_scroll_y = 0.0;
                self.tool_scroll_x = 0.0;
                self.diff_lang_menu_open = false;
                true
            }
            HitTarget::DiffToggleWordWrap => {
                self.diff_word_wrap = !self.diff_word_wrap;
                self.tool_scroll_x = 0.0;
                true
            }
            HitTarget::DiffSetImageMode(mode) => {
                self.diff_image_mode = mode;
                true
            }
            HitTarget::DiffToggleLanguageMenu => {
                self.diff_lang_menu_open = !self.diff_lang_menu_open;
                true
            }
            HitTarget::DiffOpenFind => {
                self.open_diff_find();
                true
            }
            HitTarget::DiffCloseFind => {
                self.close_diff_find();
                true
            }
            HitTarget::DiffFindStep(delta) => {
                self.step_diff_find(isize::from(delta));
                true
            }
            HitTarget::DiffScrollToRatio(ratio) => {
                let frac = (f32::from(ratio.min(1000))) / 1000.0;
                self.tool_scroll_y =
                    (self.max_tool_scroll_y * frac).clamp(0.0, self.max_tool_scroll_y);
                true
            }
            HitTarget::FocusSearch => {
                self.focus_search();
                true
            }
            HitTarget::ClearSearch => {
                self.clear_search();
                true
            }
            HitTarget::ToggleLanguageMenu => {
                self.toggle_menu(OpenMenu::Language);
                true
            }
            HitTarget::FocusLanguageSearch => {
                if self.language_menu_is_open() {
                    self.language_menu.query_all_selected = false;
                    self.clear_preedit();
                }
                true
            }
            HitTarget::ClearLanguageSearch => {
                self.language_menu_clear_search();
                true
            }
            HitTarget::ToggleLineEndingMenu => {
                self.toggle_menu(OpenMenu::LineEnding);
                true
            }
            HitTarget::ToggleIndentMenu => {
                self.toggle_menu(OpenMenu::Indent);
                true
            }
            HitTarget::ToggleBlockActionMenu(block_index) => {
                self.toggle_menu(OpenMenu::BlockActions(block_index));
                true
            }
            _ => false,
        }
    }

    /// Whether the searchable language menu currently owns keyboard and IME input.
    pub fn language_menu_is_open(&self) -> bool {
        self.open_menu == Some(OpenMenu::Language)
    }

    /// Current language-menu search query.
    pub fn language_menu_query(&self) -> &str {
        &self.language_menu.query
    }

    /// Insert committed Unicode text into the language-menu query.
    pub fn language_menu_insert(&mut self, text: &str) -> bool {
        if !self.language_menu_is_open() || text.is_empty() {
            return false;
        }
        let text = text.replace(['\n', '\r'], " ");
        if self.language_menu.query_all_selected {
            self.language_menu.query.clear();
        }
        self.language_menu.query.push_str(&text);
        self.language_menu.query_all_selected = false;
        self.reset_language_menu_filter();
        self.clear_preedit();
        true
    }

    /// Remove the selected query or its last Unicode scalar.
    pub fn language_menu_backspace(&mut self) -> bool {
        if !self.language_menu_is_open() {
            return false;
        }
        let changed =
            if self.language_menu.query_all_selected && !self.language_menu.query.is_empty() {
                self.language_menu.query.clear();
                true
            } else {
                self.language_menu.query.pop().is_some()
            };
        self.language_menu.query_all_selected = false;
        if changed {
            self.reset_language_menu_filter();
            self.clear_preedit();
        }
        changed
    }

    /// Select the complete language query for replacement by the next edit.
    pub fn language_menu_select_all(&mut self) -> bool {
        if !self.language_menu_is_open() || self.language_menu.query.is_empty() {
            return false;
        }
        let changed = !self.language_menu.query_all_selected;
        self.language_menu.query_all_selected = true;
        changed
    }

    /// Clear the language query and restore Auto as the first keyboard choice.
    pub fn language_menu_clear_search(&mut self) -> bool {
        if !self.language_menu_is_open() {
            return false;
        }
        let changed = !self.language_menu.query.is_empty()
            || self.language_menu.query_all_selected
            || self.preedit.is_some();
        self.language_menu.query.clear();
        self.language_menu.query_all_selected = false;
        self.reset_language_menu_filter();
        self.clear_preedit();
        changed
    }

    /// Move the language-menu keyboard choice up or down, wrapping at the ends.
    pub fn language_menu_move(&mut self, reverse: bool) -> bool {
        if !self.language_menu_is_open() {
            return false;
        }
        let choices = filtered_language_choices(&self.language_menu.query);
        if choices.is_empty() {
            return false;
        }
        let current = choices
            .iter()
            .position(|choice| Some(choice.hint) == self.language_menu.selected_hint);
        let next = match (current, reverse) {
            (Some(current), true) => current.checked_sub(1).unwrap_or(choices.len() - 1),
            (Some(current), false) => (current + 1) % choices.len(),
            (None, true) => choices.len() - 1,
            (None, false) => 0,
        };
        self.language_menu.selected_hint = Some(choices[next].hint);
        self.reveal_language_menu_selection();
        self.clear_preedit();
        true
    }

    /// Return the language action currently selected by keyboard navigation.
    pub fn language_menu_activate_focused(&self) -> Option<HitTarget> {
        self.language_menu_is_open()
            .then_some(self.language_menu.selected_hint)
            .flatten()
            .map(HitTarget::SetLanguage)
    }

    fn reset_language_menu_filter(&mut self) {
        self.language_menu.selected_hint = filtered_language_choices(&self.language_menu.query)
            .first()
            .map(|choice| choice.hint);
        self.language_menu.scroll_row = 0;
    }

    fn initialize_language_menu_selection(&mut self, model: &dyn UiModel) {
        if !self.language_menu_is_open()
            || !self.language_menu.query.is_empty()
            || self.language_menu.selected_hint.is_some()
        {
            return;
        }
        let Some(document_index) = model.active_document_index() else {
            return;
        };
        let document_is_open = (0..model.open_tab_count())
            .any(|tab| model.open_tab_document(tab) == Some(document_index));
        if !document_is_open {
            return;
        }
        let Some(document) = model.document(document_index) else {
            return;
        };
        let Some(block) = model.block(document_index, document.current_block_index) else {
            return;
        };
        self.language_menu.selected_hint = if block.language_auto {
            Some(AUTO_LANGUAGE_HINT)
        } else {
            let active_language = wisp_syntax::Language::from_hint(block.language);
            language_choices()
                .iter()
                .skip(1)
                .find(|choice| {
                    active_language != wisp_syntax::Language::Unknown
                        && choice.language == Some(active_language)
                })
                .map(|choice| choice.hint)
        };
        self.reveal_language_menu_selection();
    }

    fn reveal_language_menu_selection(&mut self) {
        let choices = filtered_language_choices(&self.language_menu.query);
        let visible = self.language_menu.visible_rows.max(1);
        let maximum = choices.len().saturating_sub(visible);
        let Some(selected) = choices
            .iter()
            .position(|choice| Some(choice.hint) == self.language_menu.selected_hint)
        else {
            self.language_menu.scroll_row = self.language_menu.scroll_row.min(maximum);
            return;
        };
        if selected < self.language_menu.scroll_row {
            self.language_menu.scroll_row = selected;
        } else if selected >= self.language_menu.scroll_row.saturating_add(visible) {
            self.language_menu.scroll_row = selected.saturating_add(1).saturating_sub(visible);
        }
        self.language_menu.scroll_row = self.language_menu.scroll_row.min(maximum);
    }

    fn scroll_language_menu(&mut self, delta_y: f32) -> bool {
        let choices = filtered_language_choices(&self.language_menu.query);
        let maximum = choices
            .len()
            .saturating_sub(self.language_menu.visible_rows.max(1));
        if maximum == 0 || delta_y.abs() <= f32::EPSILON {
            return false;
        }
        let row = ShellMetrics::new(self.settings.ui_font_size)
            .menu_row_height
            .max(1.0);
        let amount = ((delta_y.abs() / row).ceil() as usize).max(1);
        let next = if delta_y > 0.0 {
            self.language_menu.scroll_row.saturating_sub(amount)
        } else {
            self.language_menu
                .scroll_row
                .saturating_add(amount)
                .min(maximum)
        };
        if next == self.language_menu.scroll_row {
            return false;
        }
        self.language_menu.scroll_row = next;
        true
    }

    /// Whether the modal settings panel is currently open.
    pub fn settings_is_open(&self) -> bool {
        self.settings.open
    }

    /// Whether the settings shortcuts page is currently recording a custom global hotkey.
    pub fn is_recording_hotkey(&self) -> bool {
        self.settings.open && self.settings.recording_hotkey
    }

    /// Enter keyboard recording mode for the customizable global toggle hotkey.
    pub fn start_recording_hotkey(&mut self) {
        if self.settings.open {
            self.settings.recording_hotkey = true;
            self.settings.search_focused = false;
            self.settings.query_all_selected = false;
            self.settings.close_choice();
            self.clear_preedit();
        }
    }

    /// Exit keyboard recording mode for the global toggle hotkey.
    pub fn stop_recording_hotkey(&mut self) {
        self.settings.recording_hotkey = false;
    }

    /// Whether keyboard and IME text currently belong to settings search.
    pub fn settings_search_focused(&self) -> bool {
        self.settings.open
            && (self.settings.search_focused || self.settings.active_font_choice().is_some())
    }

    /// Current active settings query (global search or an open font picker).
    pub fn settings_query(&self) -> &str {
        if self.settings.active_font_choice().is_some() {
            &self.settings.font_picker.query
        } else {
            &self.settings.query
        }
    }

    /// Insert committed Unicode text into the active settings query.
    pub fn settings_insert(&mut self, text: &str) -> bool {
        if !self.settings_search_focused() || text.is_empty() {
            return false;
        }
        let text = text.replace(['\n', '\r'], " ");
        if self.settings.active_font_choice().is_some() {
            self.settings
                .font_picker
                .reconcile_current_when_catalog_ready = false;
            if self.settings.font_picker.query_all_selected {
                self.settings.font_picker.query.clear();
            }
            self.settings.font_picker.query.push_str(&text);
            self.settings.font_picker.query_all_selected = false;
            self.settings.rebuild_font_picker_items(true);
        } else {
            if self.settings.query_all_selected {
                self.settings.query.clear();
            }
            self.settings.query.push_str(&text);
            self.settings.query_all_selected = false;
            self.settings.scroll_y = 0.0;
        }
        self.clear_preedit();
        true
    }

    /// Remove the last Unicode scalar, or the selected active settings query.
    pub fn settings_backspace(&mut self) -> bool {
        if !self.settings_search_focused() {
            return false;
        }
        let picker = self.settings.active_font_choice().is_some();
        if picker {
            self.settings
                .font_picker
                .reconcile_current_when_catalog_ready = false;
        }
        let changed = if picker {
            if self.settings.font_picker.query_all_selected
                && !self.settings.font_picker.query.is_empty()
            {
                self.settings.font_picker.query.clear();
                true
            } else {
                self.settings.font_picker.query.pop().is_some()
            }
        } else if self.settings.query_all_selected && !self.settings.query.is_empty() {
            self.settings.query.clear();
            true
        } else {
            self.settings.query.pop().is_some()
        };
        if picker {
            self.settings.font_picker.query_all_selected = false;
        } else {
            self.settings.query_all_selected = false;
        }
        if changed {
            if picker {
                self.settings.rebuild_font_picker_items(true);
            } else {
                self.settings.scroll_y = 0.0;
            }
            self.clear_preedit();
        }
        changed
    }

    /// Select the complete settings query for the next replacement edit.
    pub fn settings_select_all(&mut self) -> bool {
        if !self.settings_search_focused() || self.settings_query().is_empty() {
            return false;
        }
        if self.settings.active_font_choice().is_some() {
            let changed = !self.settings.font_picker.query_all_selected;
            self.settings.font_picker.query_all_selected = true;
            changed
        } else {
            let changed = !self.settings.query_all_selected;
            self.settings.query_all_selected = true;
            changed
        }
    }

    /// Clear the active settings query without affecting any other query.
    pub fn settings_clear_search(&mut self) -> bool {
        if !self.settings.open {
            return false;
        }
        let picker = self.settings.active_font_choice().is_some();
        let changed = if picker {
            self.settings
                .font_picker
                .reconcile_current_when_catalog_ready = false;
            let changed = !self.settings.font_picker.query.is_empty()
                || self.settings.font_picker.query_all_selected
                || self.preedit.is_some();
            self.settings.font_picker.query.clear();
            self.settings.font_picker.query_all_selected = false;
            self.settings.rebuild_font_picker_items(true);
            changed
        } else {
            let changed = !self.settings.query.is_empty()
                || self.settings.query_all_selected
                || self.preedit.is_some();
            self.settings.query.clear();
            self.settings.query_all_selected = false;
            self.settings.scroll_y = 0.0;
            changed
        };
        self.clear_preedit();
        changed
    }

    /// Move keyboard focus through visible settings controls.
    pub fn settings_focus_next(&mut self, reverse: bool) -> bool {
        if !self.settings.open {
            return false;
        }
        if self.settings.choice.is_some() {
            return self.settings_choice_move(reverse);
        }
        let values = self.settings.focusable();
        let current = values
            .iter()
            .position(|focus| *focus == self.settings.focused)
            .unwrap_or(0);
        let next = if reverse {
            current.checked_sub(1).unwrap_or(values.len() - 1)
        } else {
            (current + 1) % values.len()
        };
        let focus = values[next];
        let changed = self.settings.focused != focus
            || self.settings.search_focused != (focus == SettingsFocus::Search);
        self.settings.focused = focus;
        self.settings.keyboard = true;
        self.settings.search_focused = focus == SettingsFocus::Search;
        self.settings.query_all_selected = false;
        self.settings.choice = None;
        self.clear_preedit();
        self.settings.reveal_keyboard_focus();
        changed
    }

    /// Move keyboard focus through the currently open settings choice list.
    pub fn settings_choice_move(&mut self, reverse: bool) -> bool {
        if !self.settings.open || self.settings.choice.is_none() {
            return false;
        }
        if let Some(choice) = self.settings.active_font_choice() {
            self.settings
                .font_picker
                .reconcile_current_when_catalog_ready = false;
            if self.settings.font_picker.items.is_empty() {
                return false;
            }
            let current = self
                .settings
                .font_picker
                .items
                .iter()
                .position(|item| Some(item.name) == self.settings.font_picker.selected_name);
            let length = self.settings.font_picker.items.len();
            let next = if reverse {
                current
                    .and_then(|index| index.checked_sub(1))
                    .unwrap_or(length - 1)
            } else {
                current.map_or(0, |index| (index + 1) % length)
            };
            let selected = self.settings.font_picker.items[next].name;
            self.settings.font_picker.selected_name = Some(selected);
            self.settings.font_picker.preferred_name = Some(selected);
            self.settings.focused = SettingsFocus::FontChoice(choice);
            self.settings.keyboard = true;
            self.settings.reveal_font_picker_selection();
            self.clear_preedit();
            return true;
        }
        if self.settings.choice != Some(SettingsChoice::Indent) {
            return false;
        }
        let choices = [
            IndentStyle::Tabs,
            IndentStyle::Spaces(2),
            IndentStyle::Spaces(4),
            IndentStyle::Spaces(8),
        ];
        let current_value = match self.settings.focused {
            SettingsFocus::IndentChoice(value) => value,
            _ => self.settings.options.indent,
        };
        let current = choices
            .iter()
            .position(|value| *value == current_value)
            .unwrap_or(0);
        let next = if reverse {
            current.checked_sub(1).unwrap_or(choices.len() - 1)
        } else {
            (current + 1) % choices.len()
        };
        self.settings.focused = SettingsFocus::IndentChoice(choices[next]);
        self.settings.keyboard = true;
        self.settings.search_focused = false;
        self.clear_preedit();
        true
    }

    /// Return the semantic action activated by Enter or Space on keyboard focus.
    pub fn settings_activate_focused(&mut self) -> Option<HitTarget> {
        if self.settings.active_font_choice().is_some() {
            self.settings.normalize_font_picker_selection();
        }
        let action = self
            .settings
            .open
            .then(|| self.settings.action_for_focus())
            .flatten();
        if matches!(action, Some(HitTarget::SetIndent(_))) {
            self.settings.choice = None;
            self.settings.choice_return = None;
            self.settings.focused = SettingsFocus::Indent;
        }
        action
    }

    /// Insert committed Unicode text into the search query.
    pub fn search_insert(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self.search_all_selected {
            self.search_query.clear();
        }
        self.search_query.push_str(text);
        self.search_all_selected = false;
        self.clear_preedit();
        true
    }

    /// Remove the last Unicode scalar from the search query.
    pub fn search_backspace(&mut self) -> bool {
        let changed = if self.search_all_selected && !self.search_query.is_empty() {
            self.search_query.clear();
            true
        } else {
            self.search_query.pop().is_some()
        };
        self.search_all_selected = false;
        if changed {
            self.clear_preedit();
        }
        changed
    }

    /// Clear the search query and active composition.
    pub fn clear_search(&mut self) -> bool {
        let changed = !self.search_query.is_empty() || self.preedit.is_some();
        self.search_query.clear();
        self.search_all_selected = false;
        self.clear_preedit();
        changed
    }

    /// Switch to Search and route keyboard/IME input to its query field.
    pub fn focus_search(&mut self) {
        self.close_open_menu();
        self.sidebar_visible = true;
        self.sidebar_view = SidebarView::Search;
        self.search_focused = true;
        self.search_all_selected = false;
        self.editor_focused = false;
        self.clear_preedit();
    }

    /// Select the whole search query for replacement by the next edit.
    pub fn search_select_all(&mut self) -> bool {
        if !self.search_focused || self.search_query.is_empty() {
            return false;
        }
        let changed = !self.search_all_selected;
        self.search_all_selected = true;
        changed
    }

    pub(crate) const fn search_all_selected(&self) -> bool {
        self.search_all_selected
    }

    /// Dismiss IME composition, a popup, settings, or sidebar search focus.
    ///
    /// The ordering lets Escape cancel composition first and a settings choice
    /// popover second without accidentally closing the complete modal.
    pub fn dismiss_overlays(&mut self) -> bool {
        if self.preedit.is_some() {
            self.clear_preedit();
            return true;
        }
        if self.open_menu.is_some() {
            self.close_open_menu();
            return true;
        }
        if self.color_picker.is_some() {
            self.color_picker = None;
            return true;
        }
        if self.settings.choice.is_some() {
            self.settings.close_choice();
            self.clear_preedit();
            return true;
        }
        if self.settings.open {
            self.close_settings();
            return true;
        }
        if self.find.open {
            self.close_find();
            return true;
        }
        if self.search_focused {
            self.search_focused = false;
            self.search_all_selected = false;
            self.clear_preedit();
            return true;
        }
        if self.renaming_document.is_some() {
            self.renaming_document = None;
            self.clear_preedit();
            return true;
        }
        if self.pending_delete_document.is_some() {
            self.pending_delete_document = None;
            return true;
        }
        if self.pending_todo_delete.is_some() {
            self.pending_todo_delete = None;
            return true;
        }
        if self.todo_input.is_some() {
            self.todo_input = None;
            self.clear_preedit();
            return true;
        }
        false
    }

    /// Whether a note is currently being renamed inline.
    pub fn is_renaming_document(&self) -> bool {
        self.renaming_document.is_some()
    }

    /// Document index currently being renamed, if any.
    pub fn renaming_document_index(&self) -> Option<usize> {
        self.renaming_document
            .as_ref()
            .map(|state| state.document_index)
    }

    /// Current text of the active inline rename field.
    pub fn rename_text(&self) -> &str {
        self.renaming_document
            .as_ref()
            .map_or("", |state| state.text.as_str())
    }

    /// Workspace document index of the rendered top-bar tab containing `(x, y)`.
    pub fn tab_slot_document_at(&self, x: f32, y: f32) -> Option<usize> {
        self.tab_slots
            .iter()
            .find_map(|(rect, index)| rect.contains(x, y).then_some(*index))
    }

    /// Whether the given window coordinate falls inside the rendered top-bar tab
    /// slot for `document_index`.
    pub fn is_tab_slot_at(&self, x: f32, y: f32, document_index: usize) -> bool {
        self.tab_slot_document_at(x, y) == Some(document_index)
    }

    /// Begin inline renaming for a sidebar note row.
    pub fn start_rename_document(&mut self, index: usize, current_name: &str) {
        self.close_open_menu();
        self.pending_delete_document = None;
        self.tab_drag = None;
        self.sidebar_drag = None;
        self.sidebar_visible = true;
        self.sidebar_view = SidebarView::Notes;
        self.search_focused = false;
        self.search_all_selected = false;
        self.editor_focused = false;
        self.find.focused = false;
        self.clear_preedit();
        self.renaming_document = Some(RenameState {
            document_index: index,
            text: current_name.to_owned(),
            all_selected: true,
            origin: RenameOrigin::Sidebar,
        });
    }

    /// Begin inline renaming directly inside a top-bar document tab without
    /// altering sidebar visibility.
    pub fn start_rename_tab(&mut self, index: usize, current_name: &str) {
        self.close_open_menu();
        self.pending_delete_document = None;
        self.tab_drag = None;
        self.sidebar_drag = None;
        self.search_focused = false;
        self.search_all_selected = false;
        self.editor_focused = false;
        self.find.focused = false;
        self.clear_preedit();
        self.renaming_document = Some(RenameState {
            document_index: index,
            text: current_name.to_owned(),
            all_selected: true,
            origin: RenameOrigin::TopTab,
        });
    }

    /// Clear the select-all highlight on the active inline rename field so
    /// subsequent typing appends to the existing text.
    pub fn clear_rename_selection(&mut self) {
        if let Some(state) = self.renaming_document.as_mut() {
            state.all_selected = false;
        }
    }

    /// Cancel inline renaming without modifying the document.
    pub fn cancel_rename_document(&mut self) {
        self.renaming_document = None;
        self.clear_preedit();
    }

    /// Insert text into the active inline rename field.
    pub fn rename_insert(&mut self, text: &str) -> bool {
        let Some(state) = self.renaming_document.as_mut() else {
            return false;
        };
        let cleaned = text.replace(['\n', '\r'], " ");
        if cleaned.is_empty() {
            return false;
        }
        if state.all_selected {
            state.text.clear();
            state.all_selected = false;
        }
        state.text.push_str(&cleaned);
        true
    }

    /// Remove the last character (or entire selected title) in the active rename field.
    pub fn rename_backspace(&mut self) -> bool {
        let Some(state) = self.renaming_document.as_mut() else {
            return false;
        };
        if state.all_selected {
            state.all_selected = false;
            if state.text.is_empty() {
                return false;
            }
            state.text.clear();
            return true;
        }
        state.text.pop().is_some()
    }

    /// Select all text in the active inline rename field.
    pub fn rename_select_all(&mut self) {
        if let Some(state) = self.renaming_document.as_mut() {
            if !state.text.is_empty() {
                state.all_selected = true;
            }
        }
    }

    /// Document index awaiting inline delete confirmation, if any.
    pub fn pending_delete_document(&self) -> Option<usize> {
        self.pending_delete_document
    }

    /// Enter inline delete confirmation for a sidebar note row.
    pub fn request_delete_document(&mut self, index: usize) {
        self.close_open_menu();
        self.renaming_document = None;
        self.pending_delete_document = Some(index);
    }

    /// Clear any pending inline delete confirmation.
    pub fn clear_pending_delete(&mut self) {
        self.pending_delete_document = None;
    }

    fn open_settings(&mut self) {
        self.close_open_menu();
        self.renaming_document = None;
        self.pending_delete_document = None;
        self.settings.before = FocusSnapshot {
            editor: self.editor_focused,
            search: self.search_focused,
        };
        self.settings.open = true;
        self.settings.selected = SettingsPage::General;
        self.settings.query.clear();
        self.settings.query_all_selected = false;
        self.settings.search_focused = false;
        self.settings.focused = SettingsFocus::Page(SettingsPage::General);
        self.settings.keyboard = false;
        self.settings.scroll_y = 0.0;
        self.settings.max_scroll_y = 0.0;
        self.settings.choice = None;
        self.settings.choice_return = None;
        self.settings.font_picker = FontPickerState::default();
        self.tab_drag = None;
        self.tab_drag_offsets.clear();
        self.sidebar_drag = None;
        self.sidebar_drag_offsets.clear();
        self.hits.clear();
        self.tab_slots.clear();
        self.sidebar_slots.clear();
        self.settings.last_card = Rect::default();
        self.settings.last_body = Rect::default();
        self.editor_focused = false;
        self.search_focused = false;
        self.search_all_selected = false;
        self.clear_preedit();
    }

    fn close_settings(&mut self) {
        if !self.settings.open {
            return;
        }
        let before = self.settings.before;
        self.settings.open = false;
        self.settings.query.clear();
        self.settings.query_all_selected = false;
        self.settings.search_focused = false;
        self.settings.recording_hotkey = false;
        self.settings.scroll_y = 0.0;
        self.settings.max_scroll_y = 0.0;
        self.settings.choice = None;
        self.settings.choice_return = None;
        self.settings.font_picker = FontPickerState::default();
        self.hits.clear();
        self.tab_slots.clear();
        self.sidebar_slots.clear();
        self.settings.last_card = Rect::default();
        self.settings.last_body = Rect::default();
        self.editor_focused = before.editor;
        self.search_focused = before.search;
        if before.editor {
            self.reveal_caret = true;
        }
        self.clear_preedit();
    }

    fn toggle_menu(&mut self, menu: OpenMenu) {
        if self.settings.open {
            return;
        }
        if self.open_menu == Some(menu) {
            self.close_open_menu();
            return;
        }
        self.close_open_menu();
        if menu == OpenMenu::Language {
            self.language_menu = LanguageMenuState {
                before: FocusSnapshot {
                    editor: self.editor_focused,
                    search: self.search_focused,
                },
                ..LanguageMenuState::default()
            };
            self.editor_focused = false;
        }
        self.open_menu = Some(menu);
        self.search_focused = false;
        self.search_all_selected = false;
        self.clear_preedit();
    }

    /// Open the editor context menu anchored at logical window coordinates `(x, y)`.
    pub fn open_editor_context_menu(&mut self, x: f32, y: f32) {
        self.clear_preedit();
        self.search_focused = false;
        self.open_menu = Some(OpenMenu::EditorContext {
            x: x.round() as i32,
            y: y.round() as i32,
        });
    }

    /// Open the Diff pane context menu anchored at logical window coordinates `(x, y)`.
    pub fn open_diff_context_menu(&mut self, pane: crate::DiffPane, x: f32, y: f32) {
        self.clear_preedit();
        self.search_focused = false;
        self.diff_find_focused = false;
        self.diff_lang_menu_open = false;
        self.diff_focused_pane = pane;
        self.open_menu = Some(OpenMenu::DiffContext {
            pane,
            x: x.round() as i32,
            y: y.round() as i32,
        });
    }

    /// Open the top-bar tab context menu for `document_index` at `(x, y)`.
    pub fn open_tab_context_menu(&mut self, document_index: usize, x: f32, y: f32) {
        self.clear_preedit();
        self.search_focused = false;
        self.tab_drag = None;
        self.sidebar_drag = None;
        self.open_menu = Some(OpenMenu::TabContext {
            document_index,
            x: x.round() as i32,
            y: y.round() as i32,
        });
    }

    /// Show the transient bottom banner allowing one-click undo after deleting a note.
    pub fn show_undo_delete_banner(&mut self, document_name: &str) {
        let display = if document_name.trim().is_empty() {
            "未命名笔记"
        } else {
            document_name
        };
        self.undo_banner = Some(UndoBanner {
            message: format!("已删除“{display}”"),
            expires_at: std::time::Instant::now() + UNDO_BANNER_DURATION,
        });
    }

    /// Dismiss the transient delete-undo banner if visible.
    pub fn dismiss_undo_banner(&mut self) {
        self.undo_banner = None;
    }

    /// Whether the transient delete-undo banner is currently visible.
    pub fn has_undo_delete_banner(&self) -> bool {
        self.undo_banner.is_some()
    }

    /// Next expiration deadline for the transient delete-undo banner, if active.
    pub fn undo_banner_deadline(&self) -> Option<std::time::Instant> {
        self.undo_banner.as_ref().map(|banner| banner.expires_at)
    }

    /// Hide the delete-undo banner once `now` passes its deadline.
    pub fn expire_undo_banner(&mut self, now: std::time::Instant) -> bool {
        if self
            .undo_banner
            .as_ref()
            .is_some_and(|banner| now >= banner.expires_at)
        {
            self.undo_banner = None;
            return true;
        }
        false
    }

    /// Close any open popup menu (language, line ending, indent, or context menu).
    pub fn close_popup_menu(&mut self) {
        self.close_open_menu();
    }

    /// Whether a block with the given stable ID is currently collapsed to a summary row.
    pub fn is_block_collapsed(&self, block_id: &str) -> bool {
        self.collapsed_blocks.contains(block_id)
    }

    /// Toggle collapse state for `block_id`, returning `true` if the block is now collapsed.
    pub fn toggle_block_collapsed(&mut self, block_id: &str) -> bool {
        if self.collapsed_blocks.remove(block_id) {
            false
        } else {
            self.collapsed_blocks.insert(block_id.to_owned());
            true
        }
    }

    /// Ensure `block_id` is expanded, returning `true` if its state changed.
    pub fn expand_block(&mut self, block_id: &str) -> bool {
        self.collapsed_blocks.remove(block_id)
    }

    /// Return all currently collapsed block IDs in deterministic sorted order.
    pub fn collapsed_block_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.collapsed_blocks.iter().cloned().collect();
        ids.sort();
        ids
    }

    /// Restore collapsed block IDs from a previous session.
    pub fn restore_collapsed_blocks(&mut self, ids: &[String]) {
        self.collapsed_blocks.clear();
        for id in ids {
            if !id.is_empty() {
                self.collapsed_blocks.insert(id.clone());
            }
        }
    }

    /// Whether Markdown blocks default to live preview editing mode.
    pub fn markdown_live_preview_default(&self) -> bool {
        self.markdown_live_preview_default
    }

    /// Update the default live-preview mode for Markdown blocks (synced from settings).
    pub fn set_markdown_live_preview_default(&mut self, enabled: bool) {
        self.markdown_live_preview_default = enabled;
        self.markdown_mode_overrides.retain(|_, v| *v != enabled);
    }

    /// Whether a block should be rendered in Markdown live-preview editing mode.
    pub fn is_markdown_preview_active(&self, block_id: &str, language: &str) -> bool {
        if !language.trim().eq_ignore_ascii_case("markdown") {
            return false;
        }
        self.markdown_mode_overrides
            .get(block_id)
            .copied()
            .unwrap_or(self.markdown_live_preview_default)
    }

    /// Toggle live-preview mode for a specific Markdown block, returning the new state.
    pub fn toggle_markdown_preview(&mut self, block_id: &str) -> bool {
        let current = self
            .markdown_mode_overrides
            .get(block_id)
            .copied()
            .unwrap_or(self.markdown_live_preview_default);
        let next = !current;
        if next == self.markdown_live_preview_default {
            self.markdown_mode_overrides.remove(block_id);
        } else {
            self.markdown_mode_overrides
                .insert(block_id.to_owned(), next);
        }
        next
    }

    /// Whether a Markdown block is currently locked to read-only preview mode.
    pub fn is_markdown_locked(&self, block_id: &str, language: &str) -> bool {
        self.is_markdown_preview_active(block_id, language)
            && self.markdown_locked_blocks.contains(block_id)
    }

    /// Toggle read-only preview lock for a Markdown block, returning the new locked state.
    pub fn toggle_markdown_lock(&mut self, block_id: &str) -> bool {
        if self.markdown_locked_blocks.remove(block_id) {
            false
        } else {
            self.markdown_locked_blocks.insert(block_id.to_owned());
            true
        }
    }

    /// Record that a fenced Markdown code block was just copied for transient UI feedback.
    pub fn mark_markdown_code_copied(&mut self, block_index: usize, start_line: usize) {
        self.copied_code_block = Some((block_index, start_line, Instant::now()));
    }

    /// Return whether the copy confirmation checkmark should be displayed for `(block_index, start_line)`.
    pub fn is_markdown_code_copied(&self, block_index: usize, start_line: usize) -> bool {
        const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1200);
        self.copied_code_block.is_some_and(|(b, l, at)| {
            b == block_index && l == start_line && at.elapsed() < COPY_FEEDBACK_DURATION
        })
    }

    /// Clear an expired code-block copy checkmark at `now`, returning whether state changed.
    pub fn expire_markdown_copy_feedback(&mut self, now: Instant) -> bool {
        const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1200);
        if let Some((_, _, at)) = self.copied_code_block {
            if now >= at + COPY_FEEDBACK_DURATION {
                self.copied_code_block = None;
                return true;
            }
        }
        false
    }

    /// Return the instant when the transient code-block copy checkmark expires.
    pub fn markdown_copy_feedback_deadline(&self) -> Option<Instant> {
        const COPY_FEEDBACK_DURATION: Duration = Duration::from_millis(1200);
        self.copied_code_block
            .map(|(_, _, at)| at + COPY_FEEDBACK_DURATION)
    }

    /// Remember the current vertical scroll offset for `doc_id`.
    pub fn remember_doc_scroll(&mut self, doc_id: &str) {
        if doc_id.is_empty() {
            return;
        }
        if self.doc_scroll_positions.len() >= 64 && !self.doc_scroll_positions.contains_key(doc_id)
        {
            self.doc_scroll_positions.clear();
        }
        self.doc_scroll_positions
            .insert(doc_id.to_owned(), self.scroll_y.max(0.0));
    }

    /// Restore the previously remembered vertical scroll offset for `doc_id` (or `0.0`).
    pub fn restore_doc_scroll(&mut self, doc_id: &str) {
        self.scroll_y = self
            .doc_scroll_positions
            .get(doc_id)
            .copied()
            .unwrap_or(0.0)
            .max(0.0);
    }

    /// Open the floating color picker popover for a color literal.
    pub fn open_color_picker(
        &mut self,
        block_index: usize,
        line: usize,
        char_start: usize,
        char_end: usize,
        rgba: [u8; 4],
        is_rgb_fn: bool,
    ) {
        let anchor = self.pointer.unwrap_or((160.0, 160.0));
        self.close_open_menu();
        self.color_picker = Some(crate::components::color_picker::ColorPickerState::new(
            block_index,
            line,
            char_start,
            char_end,
            anchor,
            rgba,
            is_rgb_fn,
        ));
    }

    /// Close the floating color picker popover.
    pub fn close_color_picker(&mut self) {
        self.color_picker = None;
    }

    /// Whether the floating color picker popover is currently open.
    pub fn color_picker_is_open(&self) -> bool {
        self.color_picker.is_some()
    }

    /// Update the open color picker from the current pointer coordinates inside the SV pad.
    pub fn color_picker_pick_sv(&mut self, window_width: f32, window_height: f32) -> bool {
        let Some((px, py)) = self.pointer else {
            return false;
        };
        let metrics = self.settings.metrics();
        let window = Rect::new(0.0, 0.0, window_width, window_height);
        let Some(picker) = self.color_picker.as_mut() else {
            return false;
        };
        let geom =
            crate::components::color_picker::color_picker_geometry(picker.anchor, window, metrics);
        picker.sat = ((px - geom.sv.x) / geom.sv.w.max(1.0)).clamp(0.0, 1.0);
        picker.val = (1.0 - (py - geom.sv.y) / geom.sv.h.max(1.0)).clamp(0.0, 1.0);
        true
    }

    /// Update the open color picker hue from the current pointer x coordinate.
    pub fn color_picker_pick_hue(&mut self, window_width: f32, window_height: f32) -> bool {
        let Some((px, _)) = self.pointer else {
            return false;
        };
        let metrics = self.settings.metrics();
        let window = Rect::new(0.0, 0.0, window_width, window_height);
        let Some(picker) = self.color_picker.as_mut() else {
            return false;
        };
        let geom =
            crate::components::color_picker::color_picker_geometry(picker.anchor, window, metrics);
        picker.hue = (((px - geom.hue.x) / geom.hue.w.max(1.0)).clamp(0.0, 1.0)) * 360.0;
        true
    }

    /// Update the open color picker alpha from the current pointer x coordinate.
    pub fn color_picker_pick_alpha(&mut self, window_width: f32, window_height: f32) -> bool {
        let Some((px, _)) = self.pointer else {
            return false;
        };
        let metrics = self.settings.metrics();
        let window = Rect::new(0.0, 0.0, window_width, window_height);
        let Some(picker) = self.color_picker.as_mut() else {
            return false;
        };
        let geom =
            crate::components::color_picker::color_picker_geometry(picker.anchor, window, metrics);
        picker.alpha = ((px - geom.alpha.x) / geom.alpha.w.max(1.0)).clamp(0.0, 1.0);
        true
    }

    /// Switch the open color picker output format (`0` = Hex, `1` = RGB, `2` = RGBA).
    pub fn color_picker_set_format(&mut self, code: u8) {
        if let Some(picker) = self.color_picker.as_mut() {
            picker.format = match code {
                1 => crate::components::color_swatch::ColorFormat::Rgb,
                2 => crate::components::color_swatch::ColorFormat::Rgba,
                _ => crate::components::color_swatch::ColorFormat::Hex,
            };
        }
    }

    /// Apply a quick preset RGBA color inside the open color picker.
    pub fn color_picker_set_preset(&mut self, rgba: [u8; 4]) {
        if let Some(picker) = self.color_picker.as_mut() {
            picker.set_rgba(rgba);
        }
    }

    /// Record a non-empty search or find query into the shared search history ring.
    pub fn record_search_history(&mut self, query: &str) {
        const MAX_SEARCH_HISTORY: usize = 25;
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        self.search_history.retain(|entry| entry != trimmed);
        self.search_history.insert(0, trimmed.to_owned());
        if self.search_history.len() > MAX_SEARCH_HISTORY {
            self.search_history.truncate(MAX_SEARCH_HISTORY);
        }
        self.search_history_idx = None;
        self.find_history_idx = None;
    }

    /// Navigate global search history (`older == true` for Up, `false` for Down).
    pub fn search_history_step(&mut self, older: bool) -> bool {
        if self.search_history.is_empty() {
            return false;
        }
        if older {
            let next_idx = match self.search_history_idx {
                None => {
                    self.search_history_draft = self.search_query.clone();
                    0
                }
                Some(idx) if idx + 1 < self.search_history.len() => idx + 1,
                Some(_) => return false,
            };
            self.search_history_idx = Some(next_idx);
            self.search_query = self.search_history[next_idx].clone();
            self.search_all_selected = false;
            true
        } else {
            let Some(idx) = self.search_history_idx else {
                return false;
            };
            if idx == 0 {
                self.search_history_idx = None;
                self.search_query = std::mem::take(&mut self.search_history_draft);
            } else {
                let next_idx = idx - 1;
                self.search_history_idx = Some(next_idx);
                self.search_query = self.search_history[next_idx].clone();
            }
            self.search_all_selected = false;
            true
        }
    }

    /// Navigate in-block find query history (`older == true` for Up, `false` for Down).
    pub fn find_history_step(&mut self, older: bool) -> bool {
        if self.search_history.is_empty() || self.find_focus_is_replace() {
            return false;
        }
        if older {
            let next_idx = match self.find_history_idx {
                None => {
                    self.find_history_draft = self.find.query.clone();
                    0
                }
                Some(idx) if idx + 1 < self.search_history.len() => idx + 1,
                Some(_) => return false,
            };
            self.find_history_idx = Some(next_idx);
            self.find.query = self.search_history[next_idx].clone();
            self.find.query_all_selected = false;
            true
        } else {
            let Some(idx) = self.find_history_idx else {
                return false;
            };
            if idx == 0 {
                self.find_history_idx = None;
                self.find.query = std::mem::take(&mut self.find_history_draft);
            } else {
                let next_idx = idx - 1;
                self.find_history_idx = Some(next_idx);
                self.find.query = self.search_history[next_idx].clone();
            }
            self.find.query_all_selected = false;
            true
        }
    }

    /// Consume the open color picker and return `(block_index, line, char_start, char_end, text)`.
    pub fn take_color_picker_replacement(
        &mut self,
    ) -> Option<(usize, usize, usize, usize, String)> {
        let picker = self.color_picker.take()?;
        let formatted = picker.formatted();
        Some((
            picker.block_index,
            picker.line,
            picker.char_start,
            picker.char_end,
            formatted,
        ))
    }

    /// Move the caret vertically across variable-height visual rows (e.g., Markdown
    /// live-preview headings, wrapped paragraphs, and table rows) using the last
    /// rendered hit geometry and caret rectangle.
    pub fn visual_move_vertical(
        &self,
        block_index: usize,
        down: bool,
    ) -> Option<crate::TextPosition> {
        let caret = self.caret_rect?;
        let cx = caret.x + caret.w * 0.5;
        let cy = caret.y + caret.h * 0.5;
        let min_dy = (caret.h * 0.45).max(4.0);

        let mut best: Option<(f32, f32, crate::TextPosition)> = None;
        // Iterate in reverse paint order so inner character hits win over outer table cell fallbacks.
        for (rect, target) in self.hits.iter().rev() {
            let HitTarget::EditorPosition {
                block_index: b_idx,
                line,
                column,
            } = *target
            else {
                continue;
            };
            if b_idx != block_index {
                continue;
            }
            let r_cy = rect.y + rect.h * 0.5;
            let dy = if down { r_cy - cy } else { cy - r_cy };
            if dy < min_dy {
                continue;
            }
            let dx = if cx < rect.x {
                rect.x - cx
            } else if cx > rect.right() {
                cx - rect.right()
            } else {
                0.0
            };
            let pos = crate::TextPosition::new(line, column);
            let better = match best {
                None => true,
                Some((best_dy, best_dx, _)) => {
                    dy < best_dy - 4.0 || ((dy - best_dy).abs() <= 4.0 && dx < best_dx)
                }
            };
            if better {
                best = Some((dy, dx, pos));
            }
        }
        best.map(|(_, _, pos)| pos)
    }

    /// Active time-bucket filter for a structured todo block.
    pub fn todo_filter(&self, block_id: &str) -> TodoFilter {
        self.todo_filters
            .get(block_id)
            .copied()
            .unwrap_or(TodoFilter::All)
    }

    /// Set the active time-bucket filter for a structured todo block.
    pub fn set_todo_filter(&mut self, block_id: &str, filter: TodoFilter) {
        if filter == TodoFilter::All {
            self.todo_filters.remove(block_id);
        } else {
            self.todo_filters.insert(block_id.to_owned(), filter);
        }
    }

    /// Whether a creation-date bucket is expanded in a structured todo block.
    ///
    /// Without an explicit user override: `Today` and `Yesterday` default to expanded,
    /// while `Earlier` defaults to expanded only when it contains open items (and collapsed
    /// when every item in `Earlier` is already completed).
    pub fn todo_bucket_expanded(
        &self,
        block_id: &str,
        bucket: TodoBucket,
        has_open_items: bool,
    ) -> bool {
        if let Some(&expanded) = self
            .todo_bucket_overrides
            .get(&(block_id.to_owned(), bucket))
        {
            return expanded;
        }
        match bucket {
            TodoBucket::Today | TodoBucket::Yesterday => true,
            TodoBucket::Earlier => has_open_items,
        }
    }

    /// Toggle expansion for a creation-date bucket in a structured todo block.
    pub fn toggle_todo_bucket(
        &mut self,
        block_id: &str,
        bucket: TodoBucket,
        has_open_items: bool,
    ) -> bool {
        let next = !self.todo_bucket_expanded(block_id, bucket, has_open_items);
        self.todo_bucket_overrides
            .insert((block_id.to_owned(), bucket), next);
        next
    }

    /// Whether any todo block input (top add field or inline item edit) is currently focused.
    pub fn todo_input_is_active(&self) -> bool {
        self.todo_input.is_some()
    }

    /// Borrow the active todo block input state, if any.
    pub fn todo_input_state(&self) -> Option<&TodoInputState> {
        self.todo_input.as_ref()
    }

    /// Focus the fixed top "+ 添加待办..." input field of a todo block.
    pub fn todo_input_focus_add(&mut self, block_id: impl Into<String>, block_index: usize) {
        let block_id = block_id.into();
        if let Some(existing) = &mut self.todo_input {
            if let TodoInputTarget::Add {
                block_id: existing_id,
                block_index: existing_index,
            } = &mut existing.target
            {
                if *existing_id == block_id {
                    *existing_index = block_index;
                    existing.all_selected = false;
                    return;
                }
            }
        }
        self.todo_input = Some(TodoInputState {
            target: TodoInputTarget::Add {
                block_id,
                block_index,
            },
            text: String::new(),
            all_selected: false,
        });
        self.search_focused = false;
        self.find.focused = false;
        self.clear_preedit();
    }

    /// Begin inline editing of an existing todo item.
    pub fn todo_input_start_edit(
        &mut self,
        block_id: impl Into<String>,
        block_index: usize,
        item_index: usize,
        initial_text: impl Into<String>,
    ) {
        self.todo_input = Some(TodoInputState {
            target: TodoInputTarget::Edit {
                block_id: block_id.into(),
                block_index,
                item_index,
            },
            text: initial_text.into(),
            all_selected: false,
        });
        self.search_focused = false;
        self.find.focused = false;
        self.clear_preedit();
    }

    /// Insert text into the active todo input field.
    pub fn todo_input_insert(&mut self, text: &str) -> bool {
        let Some(input) = &mut self.todo_input else {
            return false;
        };
        let sanitized: String = text
            .chars()
            .filter(|ch| *ch != '\r' && *ch != '\n')
            .collect();
        if sanitized.is_empty() {
            return false;
        }
        if input.all_selected {
            input.text.clear();
            input.all_selected = false;
        }
        input.text.push_str(&sanitized);
        true
    }

    /// Delete one character (or the full selection) from the active todo input field.
    pub fn todo_input_backspace(&mut self) -> bool {
        let Some(input) = &mut self.todo_input else {
            return false;
        };
        if input.all_selected {
            input.text.clear();
            input.all_selected = false;
            return true;
        }
        input.text.pop().is_some()
    }

    /// Select all text in the active todo input field.
    pub fn todo_input_select_all(&mut self) -> bool {
        let Some(input) = &mut self.todo_input else {
            return false;
        };
        if input.text.is_empty() {
            return false;
        }
        input.all_selected = true;
        true
    }

    /// Cancel and clear the active todo input focus.
    pub fn todo_input_cancel(&mut self) -> bool {
        let had = self.todo_input.take().is_some();
        if had {
            self.clear_preedit();
        }
        had
    }

    /// Clear draft text while keeping the top add field focused for rapid multi-item entry.
    pub fn todo_input_clear_text(&mut self) {
        if let Some(input) = &mut self.todo_input {
            input.text.clear();
            input.all_selected = false;
        }
    }

    /// Active pending delete/clear confirmation inside a todo block, if any.
    pub fn pending_todo_delete(&self) -> Option<&PendingTodoDelete> {
        self.pending_todo_delete.as_ref()
    }

    /// Enter inline confirmation state for deleting one todo item.
    pub fn request_delete_todo_item(
        &mut self,
        block_id: impl Into<String>,
        block_index: usize,
        item_index: usize,
    ) {
        self.pending_todo_delete = Some(PendingTodoDelete::Item {
            block_id: block_id.into(),
            block_index,
            item_index,
        });
    }

    /// Enter inline confirmation state for clearing completed items in a todo block.
    pub fn request_clear_todo_completed(
        &mut self,
        block_id: impl Into<String>,
        block_index: usize,
    ) {
        self.pending_todo_delete = Some(PendingTodoDelete::ClearCompleted {
            block_id: block_id.into(),
            block_index,
        });
    }

    /// Clear any pending todo delete/clear confirmation.
    pub fn clear_pending_todo_delete(&mut self) -> bool {
        self.pending_todo_delete.take().is_some()
    }

    /// Whether the floating in-block find/replace bar is visible.
    pub fn find_is_open(&self) -> bool {
        self.find.open
    }

    /// Whether keyboard/IME input currently belongs to the find/replace bar.
    pub fn find_is_focused(&self) -> bool {
        self.find.open && self.find.focused
    }

    /// Whether the replace input row is visible in the find bar.
    pub fn find_show_replace(&self) -> bool {
        self.find.show_replace
    }

    /// Whether the replace field (rather than query field) is focused inside the find bar.
    pub fn find_focus_is_replace(&self) -> bool {
        self.find.focus == FindFocus::Replace
    }

    /// Current in-block find query string.
    pub fn find_query(&self) -> &str {
        &self.find.query
    }

    /// Current in-block replacement string.
    pub fn find_replacement(&self) -> &str {
        &self.find.replacement
    }

    /// Whether in-block find/replace is case-sensitive.
    pub fn find_case_sensitive(&self) -> bool {
        self.find.case_sensitive
    }

    /// Open and focus the in-block find/replace bar, optionally seeding the query.
    pub fn open_find(&mut self, show_replace: bool, initial_query: Option<&str>) {
        self.close_open_menu();
        self.clear_preedit();
        self.search_focused = false;
        self.renaming_document = None;
        self.find.open = true;
        self.find.focused = true;
        if show_replace {
            self.find.show_replace = true;
        }
        self.find.focus = FindFocus::Query;
        if let Some(seed) = initial_query {
            if !seed.is_empty() {
                self.find.query = seed.to_owned();
            }
        }
        self.find.query_all_selected = !self.find.query.is_empty();
        self.find.replace_all_selected = false;
        self.editor_focused = false;
    }

    /// Close the in-block find/replace bar.
    pub fn close_find(&mut self) {
        self.find.open = false;
        self.find.focused = false;
        self.find.query_all_selected = false;
        self.find.replace_all_selected = false;
        self.clear_preedit();
    }

    /// Move focus inside the open find bar to the query (`replace == false`) or replace field.
    pub fn find_set_focus(&mut self, replace: bool) {
        if !self.find.open {
            return;
        }
        self.clear_preedit();
        self.find.focused = true;
        self.editor_focused = false;
        self.search_focused = false;
        if replace {
            self.find.show_replace = true;
            self.find.focus = FindFocus::Replace;
            self.find.replace_all_selected = !self.find.replacement.is_empty();
            self.find.query_all_selected = false;
        } else {
            self.find.focus = FindFocus::Query;
            self.find.query_all_selected = !self.find.query.is_empty();
            self.find.replace_all_selected = false;
        }
    }

    /// Blur the find bar inputs without closing the bar (e.g. when clicking back into the editor).
    pub fn find_blur(&mut self) {
        self.find.focused = false;
        self.find.query_all_selected = false;
        self.find.replace_all_selected = false;
    }

    /// Toggle case sensitivity for in-block find/replace.
    pub fn find_toggle_case(&mut self) {
        self.find.case_sensitive = !self.find.case_sensitive;
    }

    /// Toggle visibility of the replace input row.
    pub fn find_toggle_replace(&mut self) {
        self.find.show_replace = !self.find.show_replace;
        if !self.find.show_replace && self.find.focus == FindFocus::Replace {
            self.find.focus = FindFocus::Query;
        }
    }

    /// Update the painted match counter `(total, current_0based_index)`.
    pub fn find_set_matches(&mut self, total: usize, current: Option<usize>) {
        self.find.match_count = total;
        self.find.current_match = current;
    }

    /// Insert text into the focused find/replace input, preserving newlines
    /// (normalized to `\n`) and tab characters for multiline find/replace.
    pub fn find_insert(&mut self, text: &str) {
        let normalized = normalize_find_text(text);
        if normalized.is_empty() {
            return;
        }
        match self.find.focus {
            FindFocus::Query => {
                if self.find.query_all_selected {
                    self.find.query.clear();
                    self.find.query_all_selected = false;
                }
                self.find.query.push_str(&normalized);
            }
            FindFocus::Replace => {
                if self.find.replace_all_selected {
                    self.find.replacement.clear();
                    self.find.replace_all_selected = false;
                }
                self.find.replacement.push_str(&normalized);
            }
        }
    }

    /// Backspace one character (or clear all when selected) in the focused find/replace input.
    pub fn find_backspace(&mut self) {
        match self.find.focus {
            FindFocus::Query => {
                if self.find.query_all_selected {
                    self.find.query.clear();
                    self.find.query_all_selected = false;
                } else {
                    self.find.query.pop();
                }
            }
            FindFocus::Replace => {
                if self.find.replace_all_selected {
                    self.find.replacement.clear();
                    self.find.replace_all_selected = false;
                } else {
                    self.find.replacement.pop();
                }
            }
        }
    }

    /// Select all text in the focused find/replace input.
    pub fn find_select_all(&mut self) {
        match self.find.focus {
            FindFocus::Query => self.find.query_all_selected = !self.find.query.is_empty(),
            FindFocus::Replace => {
                self.find.replace_all_selected = !self.find.replacement.is_empty();
            }
        }
    }

    /// Return the full text of the focused find/replace input if selected or non-empty.
    pub fn find_selected_text(&self) -> Option<&str> {
        let text = match self.find.focus {
            FindFocus::Query => self.find.query.as_str(),
            FindFocus::Replace => self.find.replacement.as_str(),
        };
        (!text.is_empty()).then_some(text)
    }

    /// Clear the focused find/replace input (used by Cut).
    pub fn find_clear_focused(&mut self) {
        match self.find.focus {
            FindFocus::Query => {
                self.find.query.clear();
                self.find.query_all_selected = false;
            }
            FindFocus::Replace => {
                self.find.replacement.clear();
                self.find.replace_all_selected = false;
            }
        }
    }

    fn close_open_menu(&mut self) {
        let Some(menu) = self.open_menu.take() else {
            return;
        };
        if menu == OpenMenu::Language {
            let before = self.language_menu.before;
            self.language_menu = LanguageMenuState::default();
            self.editor_focused = before.editor;
            self.search_focused = before.search;
            self.search_all_selected = false;
            if before.editor {
                self.reveal_caret = true;
            }
        }
        self.clear_preedit();
    }

    fn closest_tab(&self, x: f32) -> Option<(Rect, usize)> {
        self.tab_slots.iter().copied().min_by(|(a, _), (b, _)| {
            let a_distance = (x - (a.x + a.w / 2.0)).abs();
            let b_distance = (x - (b.x + b.w / 2.0)).abs();
            a_distance.total_cmp(&b_distance)
        })
    }

    fn closest_sidebar_slot(&self, y: f32) -> Option<(Rect, usize)> {
        self.sidebar_slots.iter().copied().min_by(|(a, _), (b, _)| {
            let a_distance = (y - (a.y + a.h / 2.0)).abs();
            let b_distance = (y - (b.y + b.h / 2.0)).abs();
            a_distance.total_cmp(&b_distance)
        })
    }

    #[cfg(test)]
    pub(crate) fn tab_drag(&self) -> Option<(usize, usize, bool)> {
        self.tab_drag
            .map(|drag| (drag.from, drag.target, drag.started))
    }

    #[cfg(test)]
    pub(crate) fn sidebar_drag(&self) -> Option<(usize, usize, bool)> {
        self.sidebar_drag
            .map(|drag| (drag.from, drag.target, drag.started))
    }

    /// Clamped visual X coordinate for the currently dragged top-bar tab.
    pub(crate) fn tab_drag_visual_x(&self) -> Option<(usize, f32)> {
        let drag = self.tab_drag.filter(|drag| drag.started)?;
        let x = self.clamped_tab_drag_x(drag)?;
        Some((drag.from, x))
    }

    /// Clamped visual Y coordinate for the currently dragged sidebar note row.
    pub(crate) fn sidebar_drag_visual_y(&self) -> Option<(usize, f32)> {
        let drag = self.sidebar_drag.filter(|drag| drag.started)?;
        let y = self.clamped_sidebar_drag_y(drag)?;
        Some((drag.from, y))
    }

    /// Current animated horizontal offset for a top-bar tab.
    pub(crate) fn tab_drag_offset(&self, document_index: usize) -> f32 {
        self.tab_drag_offsets
            .get(&document_index)
            .copied()
            .unwrap_or(0.0)
    }

    /// Current animated vertical offset for a sidebar note row.
    pub(crate) fn sidebar_drag_offset(&self, document_index: usize) -> f32 {
        self.sidebar_drag_offsets
            .get(&document_index)
            .copied()
            .unwrap_or(0.0)
    }

    /// Whether any tab or sidebar drag/settle animation still needs frames.
    pub fn has_active_animations(&self) -> bool {
        if let Some(drag) = self.tab_drag.filter(|drag| drag.started) {
            for &(_, doc_index) in &self.tab_slots {
                if doc_index == drag.from {
                    continue;
                }
                let target = self.tab_drag_target_offset(doc_index);
                let current = self.tab_drag_offset(doc_index);
                if (target - current).abs() > DRAG_ANIMATION_EPSILON {
                    return true;
                }
            }
        }
        if self.tab_drag_offsets.iter().any(|(&doc_index, &current)| {
            let target = self.tab_drag_target_offset(doc_index);
            (target - current).abs() > DRAG_ANIMATION_EPSILON
        }) {
            return true;
        }
        if let Some(drag) = self.sidebar_drag.filter(|drag| drag.started) {
            for &(_, doc_index) in &self.sidebar_slots {
                if doc_index == drag.from {
                    continue;
                }
                let target = self.sidebar_drag_target_offset(doc_index);
                let current = self.sidebar_drag_offset(doc_index);
                if (target - current).abs() > DRAG_ANIMATION_EPSILON {
                    return true;
                }
            }
        }
        self.sidebar_drag_offsets
            .iter()
            .any(|(&doc_index, &current)| {
                let target = self.sidebar_drag_target_offset(doc_index);
                (target - current).abs() > DRAG_ANIMATION_EPSILON
            })
    }

    /// Advance active drag/settle animations by `dt_secs` and return whether visual offsets changed.
    pub fn step_animations(&mut self, dt_secs: f32) -> bool {
        let dt = dt_secs.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return false;
        }
        let factor = 1.0 - (-dt * DRAG_ANIMATION_SPEED).exp();
        self.ensure_drag_animation_entries();

        let mut changed = false;

        let tab_targets: HashMap<usize, f32> = self
            .tab_drag_offsets
            .keys()
            .copied()
            .map(|doc_index| (doc_index, self.tab_drag_target_offset(doc_index)))
            .collect();
        for (&doc_index, &target) in &tab_targets {
            if let Some(current) = self.tab_drag_offsets.get_mut(&doc_index) {
                let diff = target - *current;
                if diff.abs() <= DRAG_ANIMATION_EPSILON {
                    if (*current - target).abs() > f32::EPSILON {
                        *current = target;
                        changed = true;
                    }
                } else {
                    *current += diff * factor;
                    changed = true;
                }
            }
        }
        self.tab_drag_offsets.retain(|doc_index, value| {
            let target = tab_targets.get(doc_index).copied().unwrap_or(0.0);
            target.abs() > f32::EPSILON || value.abs() > DRAG_ANIMATION_EPSILON
        });

        let sidebar_targets: HashMap<usize, f32> = self
            .sidebar_drag_offsets
            .keys()
            .copied()
            .map(|doc_index| (doc_index, self.sidebar_drag_target_offset(doc_index)))
            .collect();
        for (&doc_index, &target) in &sidebar_targets {
            if let Some(current) = self.sidebar_drag_offsets.get_mut(&doc_index) {
                let diff = target - *current;
                if diff.abs() <= DRAG_ANIMATION_EPSILON {
                    if (*current - target).abs() > f32::EPSILON {
                        *current = target;
                        changed = true;
                    }
                } else {
                    *current += diff * factor;
                    changed = true;
                }
            }
        }
        self.sidebar_drag_offsets.retain(|doc_index, value| {
            let target = sidebar_targets.get(doc_index).copied().unwrap_or(0.0);
            target.abs() > f32::EPSILON || value.abs() > DRAG_ANIMATION_EPSILON
        });

        changed
    }

    fn ensure_drag_animation_entries(&mut self) {
        if let Some(drag) = self.tab_drag.filter(|drag| drag.started) {
            for &(_, doc_index) in &self.tab_slots {
                if doc_index != drag.from {
                    self.tab_drag_offsets.entry(doc_index).or_insert(0.0);
                }
            }
        }
        if let Some(drag) = self.sidebar_drag.filter(|drag| drag.started) {
            for &(_, doc_index) in &self.sidebar_slots {
                if doc_index != drag.from {
                    self.sidebar_drag_offsets.entry(doc_index).or_insert(0.0);
                }
            }
        }
    }

    fn tab_drag_stride(&self, from: usize) -> f32 {
        let gap = crate::layout::ShellMetrics::new(self.settings.ui_font_size).tab_gap;
        self.tab_slots
            .iter()
            .find(|(_, idx)| *idx == from)
            .map_or(0.0, |(rect, _)| rect.w + gap)
    }

    fn tab_drag_target_offset(&self, document_index: usize) -> f32 {
        let Some(drag) = self.tab_drag.filter(|drag| drag.started) else {
            return 0.0;
        };
        if document_index == drag.from {
            return 0.0;
        }
        let Some(from_pos) = self.tab_slots.iter().position(|(_, idx)| *idx == drag.from) else {
            return 0.0;
        };
        let Some(target_pos) = self
            .tab_slots
            .iter()
            .position(|(_, idx)| *idx == drag.target)
        else {
            return 0.0;
        };
        let Some(slot_pos) = self
            .tab_slots
            .iter()
            .position(|(_, idx)| *idx == document_index)
        else {
            return 0.0;
        };
        let stride = self.tab_drag_stride(drag.from);
        if target_pos > from_pos && slot_pos > from_pos && slot_pos <= target_pos {
            -stride
        } else if target_pos < from_pos && slot_pos >= target_pos && slot_pos < from_pos {
            stride
        } else {
            0.0
        }
    }

    fn sidebar_drag_target_offset(&self, document_index: usize) -> f32 {
        let Some(drag) = self.sidebar_drag.filter(|drag| drag.started) else {
            return 0.0;
        };
        if document_index == drag.from {
            return 0.0;
        }
        let Some(from_pos) = self
            .sidebar_slots
            .iter()
            .position(|(_, idx)| *idx == drag.from)
        else {
            return 0.0;
        };
        let Some(target_pos) = self
            .sidebar_slots
            .iter()
            .position(|(_, idx)| *idx == drag.target)
        else {
            return 0.0;
        };
        let Some(slot_pos) = self
            .sidebar_slots
            .iter()
            .position(|(_, idx)| *idx == document_index)
        else {
            return 0.0;
        };
        let stride = crate::layout::ShellMetrics::new(self.settings.ui_font_size).row_height;
        if target_pos > from_pos && slot_pos > from_pos && slot_pos <= target_pos {
            -stride
        } else if target_pos < from_pos && slot_pos >= target_pos && slot_pos < from_pos {
            stride
        } else {
            0.0
        }
    }

    fn clamped_tab_drag_x(&self, drag: TabDrag) -> Option<f32> {
        let first_x = self.tab_slots.first()?.0.x;
        let last_right = self.tab_slots.last()?.0.right();
        let from_rect = self.tab_slots.iter().find(|(_, idx)| *idx == drag.from)?.0;
        let min_x = first_x;
        let max_x = (last_right - from_rect.w).max(min_x);
        Some((from_rect.x + (drag.current_x - drag.start_x)).clamp(min_x, max_x))
    }

    fn clamped_sidebar_drag_y(&self, drag: TabDrag) -> Option<f32> {
        let first_y = self.sidebar_slots.first()?.0.y;
        let last_bottom = self.sidebar_slots.last()?.0.bottom();
        let from_rect = self
            .sidebar_slots
            .iter()
            .find(|(_, idx)| *idx == drag.from)?
            .0;
        let min_y = first_y;
        let max_y = (last_bottom - from_rect.h).max(min_y);
        Some((from_rect.y + (drag.current_y - drag.start_y)).clamp(min_y, max_y))
    }

    fn seed_tab_drop_settle(&mut self, drag: TabDrag, reordered: bool) {
        let Some(drag_x) = self.clamped_tab_drag_x(drag) else {
            return;
        };
        let Some(from_pos) = self.tab_slots.iter().position(|(_, idx)| *idx == drag.from) else {
            return;
        };
        let from_rect = self.tab_slots[from_pos].0;
        if !reordered {
            let residual = drag_x - from_rect.x;
            if residual.abs() > DRAG_ANIMATION_EPSILON {
                self.tab_drag_offsets.insert(drag.from, residual);
            }
            return;
        }
        let Some(target_pos) = self
            .tab_slots
            .iter()
            .position(|(_, idx)| *idx == drag.target)
        else {
            return;
        };
        let target_rect = self.tab_slots[target_pos].0;
        let stride = self.tab_drag_stride(drag.from);
        let new_home_x = if target_pos > from_pos {
            target_rect.right() - from_rect.w
        } else {
            target_rect.x
        };
        let mut next_offsets = HashMap::new();
        let drop_residual = drag_x - new_home_x;
        if drop_residual.abs() > DRAG_ANIMATION_EPSILON {
            next_offsets.insert(drag.from, drop_residual);
        }
        for (slot_pos, &(_, doc_index)) in self.tab_slots.iter().enumerate() {
            if doc_index == drag.from {
                continue;
            }
            let old = self.tab_drag_offset(doc_index);
            let shifted = if target_pos > from_pos && slot_pos > from_pos && slot_pos <= target_pos
            {
                old + stride
            } else if target_pos < from_pos && slot_pos >= target_pos && slot_pos < from_pos {
                old - stride
            } else {
                old
            };
            if shifted.abs() > DRAG_ANIMATION_EPSILON {
                next_offsets.insert(doc_index, shifted);
            }
        }
        self.tab_drag_offsets = next_offsets;
    }

    fn seed_sidebar_drop_settle(&mut self, drag: TabDrag, reordered: bool) {
        let Some(drag_y) = self.clamped_sidebar_drag_y(drag) else {
            return;
        };
        let Some(from_pos) = self
            .sidebar_slots
            .iter()
            .position(|(_, idx)| *idx == drag.from)
        else {
            return;
        };
        let from_rect = self.sidebar_slots[from_pos].0;
        if !reordered {
            let residual = drag_y - from_rect.y;
            if residual.abs() > DRAG_ANIMATION_EPSILON {
                self.sidebar_drag_offsets.insert(drag.from, residual);
            }
            return;
        }
        let Some(target_pos) = self
            .sidebar_slots
            .iter()
            .position(|(_, idx)| *idx == drag.target)
        else {
            return;
        };
        let target_rect = self.sidebar_slots[target_pos].0;
        let stride = crate::layout::ShellMetrics::new(self.settings.ui_font_size).row_height;
        let mut next_offsets = HashMap::new();
        let drop_residual = drag_y - target_rect.y;
        if drop_residual.abs() > DRAG_ANIMATION_EPSILON {
            // After ReorderSidebarDocument { from, to }, the moved note lives at index `drag.target`.
            next_offsets.insert(drag.target, drop_residual);
        }
        for (slot_pos, &(_, doc_index)) in self.sidebar_slots.iter().enumerate() {
            if doc_index == drag.from {
                continue;
            }
            let old = self.sidebar_drag_offset(doc_index);
            let (new_index, shifted) =
                if target_pos > from_pos && slot_pos > from_pos && slot_pos <= target_pos {
                    (doc_index.saturating_sub(1), old + stride)
                } else if target_pos < from_pos && slot_pos >= target_pos && slot_pos < from_pos {
                    (doc_index + 1, old - stride)
                } else {
                    (doc_index, old)
                };
            if shifted.abs() > DRAG_ANIMATION_EPSILON {
                next_offsets.insert(new_index, shifted);
            }
        }
        self.sidebar_drag_offsets = next_offsets;
    }

    /// Whether a popup menu is currently open.
    pub fn has_open_menu(&self) -> bool {
        self.open_menu.is_some()
    }

    /// Set active IME preedit text and cursor/selection byte range.
    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        if text.is_empty() {
            self.preedit = None;
        } else {
            self.preedit = Some(Preedit { text, cursor });
        }
    }

    /// Clear active IME composition.
    pub fn clear_preedit(&mut self) {
        self.preedit = None;
    }

    /// Request that the next draw scroll the active caret into view.
    ///
    /// Use this after edits, cursor navigation, or selecting/creating a block.
    /// It is intentionally one-shot so ordinary redraws do not undo manual
    /// wheel scrolling.
    pub fn request_reveal_caret(&mut self) {
        self.reveal_caret = true;
    }

    /// Immediately scroll the active caret into the editor viewport.
    ///
    /// Returns whether the scroll position changed. This uses the same block
    /// geometry as painting and recomputes the maximum after every edit.
    pub fn ensure_caret_visible(&mut self, renderer: &UiRenderer, model: &dyn UiModel) -> bool {
        let Some(caret) = active_caret_content_rect(model, self) else {
            return false;
        };
        let (width, height) = renderer.logical_size();
        let layout = self.layout(width, height);
        let view_height = layout.editor_viewport.h;
        if view_height <= 0.0 {
            return false;
        }
        let maximum = (document_content_height(model, self) - view_height).max(0.0);
        self.max_scroll_y = maximum;
        let margin = 4.0;
        let mut next = self.scroll_y;
        if caret.y - margin < next {
            next = caret.y - margin;
        } else if caret.bottom() + margin > next + view_height {
            next = caret.bottom() + margin - view_height;
        }
        next = next.clamp(0.0, maximum);
        if (next - self.scroll_y).abs() <= f32::EPSILON {
            return false;
        }
        self.scroll_y = next;
        true
    }

    /// Active caret rectangle from the last successfully painted frame.
    ///
    /// Coordinates are logical window coordinates and can be passed to
    /// Winit's IME cursor-area API after converting to its logical position
    /// and size types.
    pub fn caret_rect(&self) -> Option<Rect> {
        self.caret_rect
    }

    /// Draw using the renderer's current window or offscreen target.
    ///
    /// Successful draws refresh hit regions and both scroll extents. The
    /// renderer image remains available through [`UiRenderer::image`] for an
    /// offscreen target.
    pub fn draw(
        &mut self,
        renderer: &mut UiRenderer,
        model: &dyn UiModel,
        save_status: &str,
    ) -> bool {
        let typography = model.typography();
        let ui_font_size = typography.clamped_ui_font_size();
        let previous_font_revision = renderer.font_revision();
        let _ = renderer.sync_typography(typography);
        let fonts_changed = renderer.font_revision() != previous_font_revision;
        let ui_size_changed = self.settings.ui_font_size != ui_font_size;
        if self.settings.editor_font_family != typography.editor_font_family {
            self.settings.editor_font_family.clear();
            self.settings
                .editor_font_family
                .push_str(typography.editor_font_family);
        }
        if self.settings.ui_font_family != typography.ui_font_family {
            self.settings.ui_font_family.clear();
            self.settings
                .ui_font_family
                .push_str(typography.ui_font_family);
        }
        self.settings.ui_font_size = ui_font_size;
        if ui_size_changed {
            self.settings.reveal_font_picker_selection();
        }
        self.settings.refresh_font_picker_catalog();
        let options = model.options();
        let editor_size_changed =
            self.settings.options.clamped_font_size() != options.clamped_font_size();
        let line_height_changed = self.settings.options.clamped_line_height_percent()
            != options.clamped_line_height_percent();
        let word_wrap_changed = self.settings.options.word_wrap != options.word_wrap;
        self.settings.options = options;
        self.settings.window_options = model.window_options();
        if options.word_wrap {
            self.scroll_x = 0.0;
            self.max_scroll_x = 0.0;
        }
        if fonts_changed
            || ui_size_changed
            || editor_size_changed
            || line_height_changed
            || word_wrap_changed
        {
            self.hits.clear();
            self.tab_slots.clear();
            self.sidebar_slots.clear();
            self.caret_rect = None;
            self.request_reveal_caret();
        }
        self.initialize_language_menu_selection(model);
        let reveal_requested = std::mem::take(&mut self.reveal_caret);
        let diff_reveal_hunk = std::mem::take(&mut self.diff_reveal_hunk);
        let diff_find_reveal = std::mem::take(&mut self.diff_find_reveal);
        if reveal_requested && !options.word_wrap && self.sidebar_view != SidebarView::Tools {
            self.ensure_caret_visible(renderer, model);
        }
        renderer.set_theme(self.theme);
        let (width, height) = renderer.logical_size();
        let layout = self.layout(width, height);
        let mut result: Option<DrawOutput> = None;
        let mut drawn = renderer.draw(|frame| {
            result = Some(draw_shell(frame, &layout, model, self, save_status));
        });
        if reveal_requested || diff_reveal_hunk || diff_find_reveal {
            if let Some(ref painted) = result {
                let mut scroll_changed = false;
                if diff_reveal_hunk {
                    if let Some(target_y) = painted.diff_active_hunk_scroll_y {
                        let next_y = target_y.clamp(0.0, painted.max_tool_scroll_y);
                        if (next_y - self.tool_scroll_y).abs() > f32::EPSILON {
                            self.tool_scroll_y = next_y;
                            scroll_changed = true;
                        }
                    }
                }
                if diff_find_reveal {
                    if let Some(target_y) = painted.diff_find_active_scroll_y {
                        let next_y = target_y.clamp(0.0, painted.max_tool_scroll_y);
                        if (next_y - self.tool_scroll_y).abs() > f32::EPSILON {
                            self.tool_scroll_y = next_y;
                            scroll_changed = true;
                        }
                    }
                }
                if reveal_requested
                    && self.sidebar_view == SidebarView::Tools
                    && !self.diff_word_wrap
                {
                    if let Some((caret_x, view_w)) = painted.diff_active_caret_x {
                        if view_w > 0.0 {
                            let margin = 12.0;
                            let max_x = painted
                                .max_tool_scroll_x
                                .max((caret_x + margin - view_w).max(0.0));
                            let mut next_x = self.tool_scroll_x;
                            if caret_x - margin < next_x {
                                next_x = (caret_x - margin).max(0.0);
                            } else if caret_x + margin > next_x + view_w {
                                next_x = caret_x + margin - view_w;
                            }
                            next_x = next_x.clamp(0.0, max_x);
                            if (next_x - self.tool_scroll_x).abs() > f32::EPSILON {
                                self.tool_scroll_x = next_x;
                                scroll_changed = true;
                            }
                        }
                    }
                }
                if reveal_requested {
                    if let Some((caret_y, caret_h)) = painted.active_caret_content_y {
                        let view_h = layout.editor_viewport.h;
                        if view_h > 0.0 {
                            let margin = 4.0;
                            let mut next_y = self.scroll_y;
                            if caret_y - margin < next_y {
                                next_y = caret_y - margin;
                            } else if caret_y + caret_h + margin > next_y + view_h {
                                next_y = caret_y + caret_h + margin - view_h;
                            }
                            next_y = next_y.clamp(0.0, painted.max_scroll_y);
                            if (next_y - self.scroll_y).abs() > f32::EPSILON {
                                self.scroll_y = next_y;
                                scroll_changed = true;
                            }
                        }
                    }
                    if !options.word_wrap {
                        if let Some(caret_x) = painted.active_caret_x {
                            let view_w = painted.text_clip.w;
                            if view_w > 0.0 {
                                let margin = 12.0;
                                let max_x = painted
                                    .max_scroll_x
                                    .max((caret_x + margin - view_w).max(0.0));
                                let mut next_x = self.scroll_x;
                                if caret_x - margin < next_x {
                                    next_x = (caret_x - margin).max(0.0);
                                } else if caret_x + margin > next_x + view_w {
                                    next_x = caret_x + margin - view_w;
                                }
                                next_x = next_x.clamp(0.0, max_x);
                                if (next_x - self.scroll_x).abs() > f32::EPSILON {
                                    self.scroll_x = next_x;
                                    scroll_changed = true;
                                }
                            }
                        }
                    }
                }
                if scroll_changed {
                    result = None;
                    drawn = renderer.draw(|frame| {
                        result = Some(draw_shell(frame, &layout, model, self, save_status));
                    });
                }
            }
        }
        let mut stale_settings_hits = false;
        let mut syntax_pending = false;
        if let Some(result) = result {
            syntax_pending = result.syntax_pending;
            self.hits = result.hits;
            self.tab_slots = result.tab_slots;
            self.sidebar_slots = result.sidebar_slots;
            self.max_sidebar_scroll_y = result.max_sidebar_scroll_y;
            if self.sidebar_view == SidebarView::Tools {
                self.max_tool_scroll_y = result.max_tool_scroll_y;
                self.max_tool_scroll_x = result.max_tool_scroll_x;
            } else {
                self.max_scroll_y = result.max_scroll_y;
                self.max_scroll_x = result.max_scroll_x;
            }
            self.diff_splitter_rect = result.diff_splitter_rect;
            self.diff_body_rect = result.diff_body_rect;
            self.diff_image_canvas_rect = result.diff_image_canvas_rect;
            self.diff_find_match_count = result.diff_find_match_count;
            if self.diff_find_match_count == 0 {
                self.diff_find_match_index = 0;
            } else {
                self.diff_find_match_index %= self.diff_find_match_count;
            }
            self.max_update_scroll_y = result.max_update_scroll_y;
            self.update_modal_open = result.update_modal_open;
            if !self.update_modal_open {
                self.update_scroll_y = 0.0;
            }
            self.settings.max_scroll_y = result.max_settings_scroll_y;
            self.settings.last_card = result.settings_card;
            self.settings.last_body = result.settings_body;
            self.language_menu.last_card = result.language_menu_card;
            self.language_menu.visible_rows = result.language_menu_visible_rows.max(1);
            if self.language_menu_is_open() {
                self.language_menu.scroll_row = self.language_menu.scroll_row.min(
                    filtered_language_choices(&self.language_menu.query)
                        .len()
                        .saturating_sub(self.language_menu.visible_rows),
                );
            }
            self.caret_rect = result.caret_rect;
            self.overlay_hit_start = result.overlay_hit_start;
            self.sidebar_scroll_y = self.sidebar_scroll_y.clamp(0.0, self.max_sidebar_scroll_y);
            if self.sidebar_view == SidebarView::Tools {
                self.tool_scroll_y = self.tool_scroll_y.clamp(0.0, self.max_tool_scroll_y);
                self.tool_scroll_x = self.tool_scroll_x.clamp(0.0, self.max_tool_scroll_x);
            } else {
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y);
                self.scroll_x = self.scroll_x.clamp(0.0, self.max_scroll_x);
            }
            self.update_scroll_y = self.update_scroll_y.clamp(0.0, self.max_update_scroll_y);
            self.settings.scroll_y = self
                .settings
                .scroll_y
                .clamp(0.0, self.settings.max_scroll_y);
            if ui_size_changed && self.settings.open && self.settings.reveal_keyboard_focus() {
                // The frame was painted with the old scroll offset. Discard its
                // hit map and request one more frame with the newly revealed row.
                self.hits.clear();
                self.caret_rect = None;
                stale_settings_hits = true;
            }
            self.last_tree = layout.tree;
            self.last_top_bar = layout.top_bar;
            self.last_editor_viewport = layout.editor_viewport;
            self.last_text_clip = result.text_clip;
            self.last_sidebar_splitter = if layout.sidebar_visible {
                Rect::new(
                    layout.sidebar_width - 5.0,
                    44.0,
                    10.0,
                    (layout.height - 44.0).max(0.0),
                )
            } else {
                Rect::default()
            };
            if let Some((_, lh)) = result.active_caret_content_y {
                if lh > 0.0 {
                    self.last_line_height = lh;
                }
            }
        }
        drawn && !stale_settings_hits && !syntax_pending
    }

    /// Hit regions from the last successfully painted frame.
    pub fn hit_regions(&self) -> &[HitRegion] {
        &self.hits
    }

    /// Last painted editor viewport rectangle in logical pixels.
    pub fn editor_viewport_rect(&self) -> Rect {
        self.last_editor_viewport
    }

    /// Last painted editor text clip rectangle (excluding the line-number gutter).
    pub fn editor_text_clip(&self) -> Rect {
        self.last_text_clip
    }

    /// Whether the pointer currently rests over the top tab bar without a
    /// modal or popup open.
    pub fn pointer_in_top_bar(&self) -> bool {
        !self.settings.open
            && !self.language_menu_is_open()
            && self.open_menu.is_none()
            && self
                .pointer
                .is_some_and(|(x, y)| self.last_top_bar.contains(x, y))
    }

    /// Approximate number of editor lines visible in one viewport page.
    pub fn editor_page_lines(&self) -> usize {
        let lh = self.last_line_height.max(12.0);
        ((self.last_editor_viewport.h / lh).floor() as usize).max(1)
    }

    /// Scroll the editor viewport directly by `(dx, dy)` pixels (positive scrolls right/down).
    /// Returns `true` if either scroll offset changed.
    pub fn scroll_editor_by(&mut self, dx: f32, dy: f32) -> bool {
        let next_y = (self.scroll_y + dy).clamp(0.0, self.max_scroll_y);
        let next_x = (self.scroll_x + dx).clamp(0.0, self.max_scroll_x);
        let changed = (next_y - self.scroll_y).abs() > f32::EPSILON
            || (next_x - self.scroll_x).abs() > f32::EPSILON;
        self.scroll_y = next_y;
        self.scroll_x = next_x;
        changed
    }

    /// Scroll the active tool viewport directly by `(dx, dy)` pixels (positive scrolls right/down).
    /// Returns `true` if either scroll offset changed.
    pub fn scroll_tool_by(&mut self, dx: f32, dy: f32) -> bool {
        let next_y = (self.tool_scroll_y + dy).clamp(0.0, self.max_tool_scroll_y);
        let next_x = (self.tool_scroll_x + dx).clamp(0.0, self.max_tool_scroll_x);
        let changed = (next_y - self.tool_scroll_y).abs() > f32::EPSILON
            || (next_x - self.tool_scroll_x).abs() > f32::EPSILON;
        self.tool_scroll_y = next_y;
        self.tool_scroll_x = next_x;
        changed
    }

    /// Logical rectangle of the scrollable Diff code body from the last frame.
    pub fn diff_body_rect(&self) -> Rect {
        if self.diff_body_rect.w > 0.0 && self.diff_body_rect.h > 0.0 {
            self.diff_body_rect
        } else {
            self.last_editor_viewport
        }
    }

    /// Resolve a window coordinate `(x, y)` to the nearest painted Diff `(pane, line, column)`.
    ///
    /// Coordinates outside the Diff body are clamped inside it so mouse drag-selection
    /// continues smoothly when the pointer leaves the pane bounds.
    pub fn diff_position_at(
        &self,
        x: f32,
        y: f32,
        preferred_pane: Option<crate::DiffPane>,
    ) -> Option<(crate::DiffPane, usize, usize)> {
        let vp = self.diff_body_rect();
        let cx = if vp.w > 0.0 {
            x.clamp(vp.x, (vp.right() - 1.0).max(vp.x))
        } else {
            x
        };
        let cy = if vp.h > 0.0 {
            y.clamp(vp.y, (vp.bottom() - 1.0).max(vp.y))
        } else {
            y
        };

        let mut best: Option<(f32, f32, (crate::DiffPane, usize, usize))> = None;
        for (rect, target) in self.hits.iter().rev() {
            let pos = match *target {
                HitTarget::DiffPosition { pane, line, column } => (pane, line, column),
                HitTarget::DiffGutter { pane, line } => (pane, line, 0),
                _ => continue,
            };
            if let Some(pref) = preferred_pane {
                if pos.0 != pref {
                    continue;
                }
            }
            let dy = if cy < rect.y {
                rect.y - cy
            } else if cy > rect.bottom() {
                cy - rect.bottom()
            } else {
                0.0
            };
            let dx = if cx < rect.x {
                rect.x - cx
            } else if cx > rect.right() {
                cx - rect.right()
            } else {
                0.0
            };
            if dy == 0.0 && dx == 0.0 {
                return Some(pos);
            }
            let better = match best {
                None => true,
                Some((best_dy, best_dx, _)) => {
                    dy < best_dy - 0.5 || ((dy - best_dy).abs() <= 0.5 && dx < best_dx)
                }
            };
            if better {
                best = Some((dy, dx, pos));
            }
        }
        best.map(|(_, _, pos)| pos)
    }

    /// Return the Diff pane (`Left` or `Right`) under logical coordinate `(x, y)`, if any.
    pub fn diff_pane_at(&self, x: f32, y: f32) -> Option<crate::DiffPane> {
        for (rect, target) in self.hits.iter().rev() {
            if !rect.contains(x, y) {
                continue;
            }
            match *target {
                HitTarget::DiffPosition { pane, .. }
                | HitTarget::DiffGutter { pane, .. }
                | HitTarget::DiffFocusPane(pane) => return Some(pane),
                _ => {}
            }
        }
        if self.diff_body_rect.w > 0.0 && self.diff_body_rect.contains(x, y) {
            let split_x = self.diff_body_rect.x + self.diff_body_rect.w * self.diff_split_ratio;
            return Some(if x <= split_x {
                crate::DiffPane::Left
            } else {
                crate::DiffPane::Right
            });
        }
        None
    }

    /// Resolve a window coordinate `(x, y)` to the nearest painted editor `(block_index, line, column)`.
    ///
    /// Coordinates outside the editor viewport are clamped inside it so mouse drag-selection
    /// continues smoothly when the pointer leaves the editor bounds.
    pub fn editor_position_at(
        &self,
        x: f32,
        y: f32,
        preferred_block: Option<usize>,
    ) -> Option<(usize, usize, usize)> {
        let vp = self.last_editor_viewport;
        let cx = if vp.w > 0.0 {
            x.clamp(vp.x, (vp.right() - 1.0).max(vp.x))
        } else {
            x
        };
        let cy = if vp.h > 0.0 {
            y.clamp(vp.y, (vp.bottom() - 1.0).max(vp.y))
        } else {
            y
        };

        let mut best: Option<(f32, f32, (usize, usize, usize))> = None;
        // Iterate in reverse paint order so inner character hits win over outer table cell fallbacks.
        for (rect, target) in self.hits.iter().rev() {
            let pos = match *target {
                HitTarget::EditorPosition {
                    block_index,
                    line,
                    column,
                } => (block_index, line, column),
                HitTarget::EditorGutter { block_index, line } => (block_index, line, 0),
                _ => continue,
            };
            if let Some(pref) = preferred_block {
                if pos.0 != pref {
                    continue;
                }
            }
            let dy = if cy < rect.y {
                rect.y - cy
            } else if cy > rect.bottom() {
                cy - rect.bottom()
            } else {
                0.0
            };
            let dx = if cx < rect.x {
                rect.x - cx
            } else if cx > rect.right() {
                cx - rect.right()
            } else {
                0.0
            };
            if dy == 0.0 && dx == 0.0 {
                return Some(pos);
            }
            let better = match best {
                None => true,
                Some((best_dy, best_dx, _)) => {
                    dy < best_dy - 0.5 || ((dy - best_dy).abs() <= 0.5 && dx < best_dx)
                }
            };
            if better {
                best = Some((dy, dx, pos));
            }
        }
        best.map(|(_, _, pos)| pos)
    }

    /// Suggested mouse pointer cursor shape at logical window coordinate `(x, y)`.
    pub fn cursor_kind_at(&self, x: f32, y: f32) -> CursorKind {
        if !self.settings.open
            && self.open_menu.is_none()
            && self.sidebar_visible
            && self.last_sidebar_splitter.contains(x, y)
        {
            return CursorKind::ColResize;
        }
        if !self.settings.open
            && self.open_menu.is_none()
            && self.sidebar_view == SidebarView::Tools
            && self.active_tool == ToolKind::Diff
            && self.diff_image_mode == crate::DiffImageMode::Slider
            && (self.diff_image_slider_dragging
                || (self.diff_image_canvas_rect.w > 20.0
                    && self.diff_image_canvas_rect.contains(x, y)))
        {
            return CursorKind::ColResize;
        }
        if !self.settings.open
            && self.open_menu.is_none()
            && self.sidebar_view == SidebarView::Tools
            && self.active_tool == ToolKind::Diff
            && self.diff_view_mode == crate::DiffViewMode::Split
            && (self.diff_splitter_dragging || self.diff_splitter_rect.contains(x, y))
        {
            let on_hunk_btn = self.hits.iter().rev().any(|(rect, target)| {
                rect.contains(x, y) && matches!(target, HitTarget::DiffApplyHunk { .. })
            });
            if !on_hunk_btn {
                return CursorKind::ColResize;
            }
        }
        let target = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, target)| *target);
        match target {
            Some(
                HitTarget::EditorPosition { .. }
                | HitTarget::DiffFocusPane(_)
                | HitTarget::DiffPosition { .. }
                | HitTarget::ToolInputPosition { .. }
                | HitTarget::RegexTool(crate::RegexToolAction::Focus(_))
                | HitTarget::FocusSearch
                | HitTarget::FocusRenameInput
                | HitTarget::FocusSettingsSearch
                | HitTarget::FocusLanguageSearch
                | HitTarget::FindFocusQuery
                | HitTarget::FindFocusReplace
                | HitTarget::Todo(TodoAction::FocusInput { .. })
                | HitTarget::Todo(TodoAction::StartEditItem { .. }),
            ) => CursorKind::Text,
            Some(HitTarget::EditorGutter { .. }) => CursorKind::Default,
            Some(_) => CursorKind::Pointer,
            None => CursorKind::Default,
        }
    }

    /// Maximum scroll of the main block viewport from the last drawn frame.
    pub fn max_scroll_y(&self) -> f32 {
        self.max_scroll_y
    }

    /// Maximum horizontal scroll of the main block viewport from the last drawn frame.
    pub fn max_scroll_x(&self) -> f32 {
        self.max_scroll_x
    }

    /// Maximum scroll of the sidebar content from the last drawn frame.
    pub fn max_sidebar_scroll_y(&self) -> f32 {
        self.max_sidebar_scroll_y
    }

    /// Maximum vertical scroll of the active tool workspace from the last drawn frame.
    pub fn max_tool_scroll_y(&self) -> f32 {
        self.max_tool_scroll_y
    }

    /// Maximum horizontal scroll of the active tool workspace from the last drawn frame.
    pub fn max_tool_scroll_x(&self) -> f32 {
        self.max_tool_scroll_x
    }
}

fn is_overlay_action(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::ToggleSettingsMenu
            | HitTarget::ToggleLanguageMenu
            | HitTarget::FocusLanguageSearch
            | HitTarget::ClearLanguageSearch
            | HitTarget::ToggleLineEndingMenu
            | HitTarget::ToggleIndentMenu
            | HitTarget::ToggleBlockActionMenu(_)
            | HitTarget::NewDocument
            | HitTarget::ReopenClosedDocument
            | HitTarget::ShowAllDocuments
            | HitTarget::StartRenameTab(_)
            | HitTarget::DuplicateDocument(_)
            | HitTarget::CloseDocument(_)
            | HitTarget::CloseOtherDocuments(_)
            | HitTarget::CloseDocumentsToRight(_)
            | HitTarget::ConfirmDeleteDocument(_)
            | HitTarget::UndoDeleteDocument
            | HitTarget::DismissUndoBanner
            | HitTarget::SetLanguage(_)
            | HitTarget::SetLineEnding(_)
            | HitTarget::SetIndent(_)
            | HitTarget::EditorCut
            | HitTarget::EditorCopy
            | HitTarget::EditorPaste
            | HitTarget::EditorSelectAll
            | HitTarget::EditorFormat
            | HitTarget::RunBlockAction { .. }
            | HitTarget::NewBlock
    )
}

fn is_menu_selection(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::NewDocument
            | HitTarget::ReopenClosedDocument
            | HitTarget::ShowAllDocuments
            | HitTarget::StartRenameTab(_)
            | HitTarget::DuplicateDocument(_)
            | HitTarget::CloseDocument(_)
            | HitTarget::CloseOtherDocuments(_)
            | HitTarget::CloseDocumentsToRight(_)
            | HitTarget::ConfirmDeleteDocument(_)
            | HitTarget::SetLanguage(_)
            | HitTarget::SetLineEnding(_)
            | HitTarget::SetIndent(_)
            | HitTarget::EditorCut
            | HitTarget::EditorCopy
            | HitTarget::EditorPaste
            | HitTarget::EditorSelectAll
            | HitTarget::EditorFormat
            | HitTarget::RunBlockAction { .. }
            | HitTarget::NewBlock
    )
}

fn is_editor_action(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::SelectDocument(_)
            | HitTarget::SelectBlock(_)
            | HitTarget::NewBlock
            | HitTarget::NewTodoBlock
            | HitTarget::EditorPosition { .. }
            | HitTarget::EditorGutter { .. }
            | HitTarget::ToggleMarkdownTask { .. }
            | HitTarget::CopyMarkdownCodeBlock { .. }
            | HitTarget::MutateMarkdownTable { .. }
            | HitTarget::SelectSearchResult(_)
    )
}

fn normalize_find_text(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                normalized.push('\n');
            }
            '\n' | '\t' => normalized.push(ch),
            c if c.is_control() => {}
            other => normalized.push(other),
        }
    }
    normalized
}

impl Default for ShellState {
    fn default() -> Self {
        Self::new(ThemeMode::Dark)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use wisp_syntax::Language;

    use super::*;
    use crate::test_support::{MockModel, MockText};
    use crate::ShortcutView;

    #[test]
    fn find_insert_preserves_multiline_and_tabs() {
        let mut state = ShellState::new(ThemeMode::Dark);
        state.open_find(true, None);
        state.find_insert("a\tb\r\nc\rd\0e");
        assert_eq!(state.find_query(), "a\tb\nc\nde");

        state.find_set_focus(true);
        state.find_insert("x\ty\nz");
        assert_eq!(state.find_replacement(), "x\ty\nz");
    }

    const TEST_SHORTCUT: ShortcutView<'static> = ShortcutView {
        category: "Editor",
        label: "Example command",
        keys: "⌘E",
    };
    static MANY_SHORTCUTS: [ShortcutView<'static>; 20] = [TEST_SHORTCUT; 20];

    #[test]
    fn language_choices_cover_all_supported_languages_after_auto_and_text() {
        let choices = language_choices();
        let expected_languages = Language::supported().len();
        assert_eq!(expected_languages, 83);
        assert_eq!(choices.len(), expected_languages + 4);
        assert_eq!(choices[0].hint, AUTO_LANGUAGE_HINT);
        assert_eq!(choices[1].hint, Language::Text.canonical_id());
        assert_eq!(choices[2].hint, MATH_LANGUAGE_HINT);
        assert_eq!(choices[3].hint, TODO_LANGUAGE_HINT);
        assert_eq!(
            choices
                .iter()
                .map(|choice| choice.hint)
                .collect::<HashSet<_>>()
                .len(),
            expected_languages + 4
        );
        assert_eq!(
            choices[4..]
                .iter()
                .map(|choice| choice.hint)
                .collect::<Vec<_>>(),
            Language::supported()
                .iter()
                .map(|language| language.canonical_id())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn language_filter_matches_only_labels_ids_and_hint_aliases() {
        for (query, expected) in [
            ("PY", Language::Python),
            ("GoLaNg", Language::Go),
            ("POSTGRES", Language::Sql),
            ("Dockerfile", Language::Dockerfile),
            ("Makefile", Language::Makefile),
            ("C++", Language::Cpp),
            ("F#", Language::FSharp),
        ] {
            let choices = filtered_language_choices(query);
            assert!(
                choices.iter().any(|choice| {
                    choice.label == expected.display_name()
                        && choice.hint == expected.canonical_id()
                }),
                "{query:?} must find {}",
                expected.display_name()
            );
        }

        for query in [
            "Dockerfile.py",
            "CMakeLists.txt",
            ".env.json",
            "README.md",
            ".rs",
            "src/main.rs",
        ] {
            assert!(
                filtered_language_choices(query).is_empty(),
                "filename-like query {query:?} must not infer a language"
            );
        }
    }

    #[test]
    fn unknown_manual_hint_does_not_select_a_known_language() {
        assert!(!language_hint_matches("MyDSL", "markdown"));
        assert!(!language_hint_matches("Dockerfile.py", "dockerfile"));
        assert!(!language_hint_matches("auto", "auto"));
    }

    #[test]
    fn constructor_sets_interactive_defaults() {
        let state = ShellState::new(ThemeMode::Light);
        assert_eq!(state.theme, ThemeMode::Light);
        assert!(state.sidebar_visible);
        assert!(state.editor_focused);
        assert!(state.caret_visible);
        assert_eq!(state.sidebar_width, DEFAULT_SIDEBAR_WIDTH);
    }

    #[test]
    fn local_actions_toggle_shell_state() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSidebar));
        assert!(!state.sidebar_visible);
        assert!(state.apply_local(HitTarget::ToggleTheme));
        assert_eq!(state.theme, ThemeMode::Light);
        assert!(!state.apply_local(HitTarget::NewBlock));
    }

    #[test]
    fn empty_preedit_clears_composition() {
        let mut state = ShellState::default();
        state.set_preedit("拼".to_owned(), Some((3, 3)));
        assert!(state.preedit.is_some());
        state.set_preedit(String::new(), None);
        assert!(state.preedit.is_none());
    }

    #[test]
    fn selected_search_query_is_replaced_or_deleted_as_a_unit() {
        let mut state = ShellState {
            sidebar_visible: false,
            ..ShellState::default()
        };
        state.focus_search();
        assert!(state.sidebar_visible);
        assert!(state.search_insert("中文 query"));
        assert!(state.search_select_all());
        assert!(state.search_insert("替换"));
        assert_eq!(state.search_query, "替换");
        assert!(state.search_select_all());
        assert!(state.search_backspace());
        assert!(state.search_query.is_empty());

        assert!(state.search_insert("a界"));
        assert!(state.search_backspace());
        assert_eq!(state.search_query, "a");
    }

    #[test]
    fn popup_menus_and_modal_settings_dismiss_in_order() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.settings_is_open());
        assert_eq!(state.open_menu, None);
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(!state.settings_is_open());
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert_eq!(state.open_menu, Some(OpenMenu::Language));
        assert!(state.apply_local(HitTarget::ToggleIndentMenu));
        assert_eq!(state.open_menu, Some(OpenMenu::Indent));
        assert!(state.dismiss_overlays());
        assert_eq!(state.open_menu, None);
        assert!(!state.dismiss_overlays());
    }

    #[test]
    fn language_menu_search_navigation_and_focus_are_isolated() {
        let mut state = ShellState::default();
        assert!(state.editor_focused);
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.language_menu_is_open());
        assert!(!state.editor_focused);
        assert_eq!(state.language_menu_query(), "");
        assert_eq!(state.language_menu_activate_focused(), None);

        assert!(state.language_menu_insert("type"));
        assert_eq!(state.language_menu_query(), "type");
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("typescript"))
        );
        assert!(state.language_menu_select_all());
        assert!(state.language_menu_insert("rust"));
        assert_eq!(state.language_menu_query(), "rust");
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("rust"))
        );
        assert!(state.language_menu_clear_search());
        assert!(state.language_menu_move(false));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("text"))
        );

        state.set_preedit("输入".to_owned(), Some((0, 3)));
        assert!(state.dismiss_overlays());
        assert!(state.language_menu_is_open());
        assert!(state.preedit.is_none());
        assert!(state.dismiss_overlays());
        assert!(!state.language_menu_is_open());
        assert!(state.editor_focused);
        assert!(state.language_menu_query().is_empty());

        state.focus_search();
        assert!(state.search_focused);
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(!state.search_focused);
        assert!(state.dismiss_overlays());
        assert!(state.search_focused);
        assert!(!state.editor_focused);
    }

    #[test]
    fn language_menu_initial_focus_tracks_the_active_block() {
        let mut model = MockModel::mixed();
        model.documents[0].blocks[0].language = "rust".to_owned();
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(520.0, 260.0, 1.0, state.theme)
            .expect("offscreen renderer must load platform fonts");

        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.draw(&mut renderer, &model, ""));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("rust"))
        );

        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        model.documents[0].blocks[0].language_auto = true;
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.draw(&mut renderer, &model, ""));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("auto"))
        );

        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        model.documents[0].blocks[0].language = "MyDSL".to_owned();
        model.documents[0].blocks[0].language_auto = false;
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.draw(&mut renderer, &model, ""));
        assert_eq!(state.language_menu_activate_focused(), None);
        assert!(state.language_menu_move(false));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage("auto"))
        );

        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(state.language_menu_move(true));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage(
                wisp_syntax::Language::supported()
                    .last()
                    .map_or("text", |language| language.canonical_id())
            ))
        );
    }

    #[test]
    fn language_menu_wheel_scrolls_only_its_single_column() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(520.0, 260.0, 1.0, state.theme)
            .expect("offscreen renderer must load platform fonts");
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(state.language_menu.visible_rows < language_choices().len());
        let card = state.language_menu.last_card;
        state.pointer = Some((card.x + card.w / 2.0, card.y + card.h / 2.0));
        let editor_scroll = state.scroll_y;

        assert!(state.wheel(-80.0));
        assert!(state.language_menu.scroll_row > 0);
        assert_eq!(state.scroll_y, editor_scroll);
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(!state
            .hit_regions()
            .iter()
            .any(|(_, action)| *action == HitTarget::SetLanguage("auto")));

        assert!(state.language_menu_move(false));
        assert_eq!(
            state.language_menu_activate_focused(),
            Some(HitTarget::SetLanguage(MATH_LANGUAGE_HINT))
        );
    }

    #[test]
    fn modal_settings_replace_background_hits_and_keep_choices_open() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");

        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert!(state.settings_is_open());
        assert!(!state.hit_regions().iter().any(|(_, action)| matches!(
            action,
            HitTarget::NewDocument | HitTarget::EditorPosition { .. }
        )));
        let settings_theme = state
            .hit_regions()
            .iter()
            .rev()
            .find(|(_, action)| *action == HitTarget::SetTheme(ThemeMode::Light))
            .map(|(rect, _)| *rect)
            .expect("settings panel must expose an explicit light-theme choice");
        let action = state.pointer_down(
            settings_theme.x + settings_theme.w / 2.0,
            settings_theme.y + settings_theme.h / 2.0,
        );
        assert_eq!(action, Some(HitTarget::SetTheme(ThemeMode::Light)));
        assert!(state.settings_is_open());
        assert!(!state.apply_local(action.expect("painted settings row must be actionable")));

        let card = state.settings.last_card;
        assert_eq!(
            state.pointer_down(card.x - 1.0, card.y - 1.0),
            Some(HitTarget::CloseSettings)
        );
        assert!(state.apply_local(HitTarget::CloseSettings));
        assert!(!state.settings_is_open());
        assert!(state.hit_regions().is_empty());
    }

    #[test]
    fn settings_query_is_independent_and_page_selection_exits_global_results() {
        let mut state = ShellState {
            search_query: "note query".to_owned(),
            ..ShellState::default()
        };
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::FocusSettingsSearch));
        assert!(state.settings_insert("字号"));
        assert_eq!(state.settings_query(), "字号");
        assert_eq!(state.search_query, "note query");

        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Shortcuts)));
        assert!(state.settings_query().is_empty());
        assert_eq!(state.settings.selected, SettingsPage::Shortcuts);
        assert!(!state.settings_search_focused());
    }

    #[test]
    fn indent_choice_supports_keyboard_cycle_and_activation_without_closing_modal() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Editor)));
        state.settings.focused = SettingsFocus::Indent;
        state.settings.keyboard = true;
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::Indent)));
        assert_eq!(
            state.settings.focused,
            SettingsFocus::IndentChoice(IndentStyle::Spaces(4))
        );
        assert!(state.settings_choice_move(false));
        assert_eq!(
            state.settings_activate_focused(),
            Some(HitTarget::SetIndent(IndentStyle::Spaces(8)))
        );
        assert_eq!(state.settings.choice, None);
        assert_eq!(state.settings.focused, SettingsFocus::Indent);
        assert!(state.settings_is_open());
    }

    #[test]
    fn font_picker_query_is_independent_and_escape_restores_global_search_focus() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::FocusSettingsSearch));
        assert!(state.settings_insert("字体"));
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
        assert_eq!(state.settings_query(), "");
        assert!(state.settings_search_focused());

        assert!(state.settings_insert("mono"));
        assert_eq!(state.settings_query(), "mono");
        assert_eq!(state.settings.query, "字体");
        assert!(state.settings_select_all());
        assert!(state.settings_insert("Menlo"));
        assert_eq!(state.settings_query(), "Menlo");
        assert_eq!(state.settings.query, "字体");

        assert!(state.dismiss_overlays());
        assert!(state.settings_is_open());
        assert_eq!(state.settings.choice, None);
        assert_eq!(state.settings_query(), "字体");
        assert!(state.settings_search_focused());
        assert_eq!(state.settings.focused, SettingsFocus::Search);
    }

    #[test]
    fn editor_font_picker_prioritizes_monospace_and_activates_filtered_first_item() {
        let catalog = crate::load_font_catalog();
        let choices = filtered_font_choices(SettingsChoice::EditorFont, "");
        assert!(choices.first().is_some_and(|item| item.is_default));
        let first_proportional = choices
            .iter()
            .position(|item| !item.is_default && !item.monospace);
        if let Some(index) = first_proportional {
            assert!(choices[index..].iter().all(|item| !item.monospace));
        }

        let query = catalog.first().map_or("default", |family| family.name);
        let expected = filtered_font_choices(SettingsChoice::EditorFont, query)
            .first()
            .map(|item| item.name)
            .expect("default or an installed font must match the query");
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
        assert!(state.settings_insert(query));
        assert_eq!(
            state.settings_activate_focused(),
            Some(HitTarget::SetEditorFontFamily(expected))
        );
        assert!(!state.apply_local(HitTarget::SetEditorFontFamily(expected)));
        assert!(state.settings_is_open());
        assert_eq!(state.settings.choice, None);
    }

    #[test]
    fn catalog_ready_reconciles_untouched_picker_but_not_user_input() {
        let family = crate::load_font_catalog()
            .first()
            .map(|font| font.name)
            .expect("system font catalog must expose a family");
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        state.settings.editor_font_family = family.to_owned();
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));

        state.settings.font_picker.selected_name = Some("");
        state.settings.font_picker.catalog_loaded = false;
        state
            .settings
            .font_picker
            .reconcile_current_when_catalog_ready = true;
        state.settings.refresh_font_picker_catalog();
        assert_eq!(state.settings.font_picker.selected_name, Some(family));

        state
            .settings
            .font_picker
            .reconcile_current_when_catalog_ready = true;
        assert!(state.settings_insert("user query"));
        assert!(
            !state
                .settings
                .font_picker
                .reconcile_current_when_catalog_ready
        );
        let selected_after_input = state.settings.font_picker.selected_name;
        state.settings.font_picker.catalog_loaded = false;
        state.settings.refresh_font_picker_catalog();
        assert_eq!(
            state.settings.font_picker.selected_name,
            selected_after_input
        );
    }

    #[test]
    fn clearing_an_empty_font_result_restores_the_configured_family() {
        let family = crate::load_font_catalog()
            .first()
            .map(|font| font.name)
            .expect("system font catalog must expose a family");
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        state.settings.editor_font_family = family.to_owned();
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
        assert_eq!(state.settings.font_picker.selected_name, Some(family));

        assert!(state.settings_insert("__font_name_that_cannot_exist__"));
        assert_eq!(state.settings.font_picker.selected_name, None);
        assert_eq!(state.settings_activate_focused(), None);
        assert!(state.settings_clear_search());
        assert_eq!(state.settings.font_picker.selected_name, Some(family));
        assert_eq!(
            state.settings_activate_focused(),
            Some(HitTarget::SetEditorFontFamily(family))
        );
    }

    #[test]
    fn unavailable_configured_family_uses_default_without_erasing_its_name() {
        crate::load_font_catalog();
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        state.settings.ui_font_family = "__missing_ui_font__".to_owned();
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::UiFont,)));

        assert_eq!(state.settings.ui_font_family, "__missing_ui_font__");
        assert_eq!(state.settings.font_picker.selected_name, Some(""));
        assert_eq!(
            state.settings_activate_focused(),
            Some(HitTarget::SetUiFontFamily(""))
        );
    }

    #[test]
    fn settings_wheel_is_modal_and_tab_reveals_offscreen_controls() {
        let mut model = MockModel::mixed();
        model.shortcuts = &MANY_SHORTCUTS;
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
            .expect("offscreen renderer must load platform fonts");
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::FocusSettingsSearch));
        assert!(state.settings_insert("e"));
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert!(state.settings.max_scroll_y > 0.0);

        let body = state.settings.last_body;
        state.pointer = Some((body.x + body.w / 2.0, body.y + body.h / 2.0));
        let editor_scroll = state.scroll_y;
        assert!(state.wheel(-80.0));
        assert!(state.settings.scroll_y > 0.0);
        assert_eq!(state.scroll_y, editor_scroll);

        state.settings.scroll_y = state.settings.max_scroll_y;
        state.settings.focused = SettingsFocus::Page(SettingsPage::Shortcuts);
        let old_scroll = state.settings.scroll_y;
        assert!(state.settings_focus_next(false));
        assert_eq!(state.settings.focused, SettingsFocus::AlwaysOnTop);
        assert!(state.settings.scroll_y < old_scroll);
    }

    #[test]
    fn narrow_settings_tab_focus_matches_painted_hits_at_min_and_max_ui_size() {
        for ui_font_size in [10, 24] {
            let mut model = MockModel::mixed();
            model.typography.ui_font_size = ui_font_size;
            let mut state = ShellState::default();
            let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
                .expect("offscreen renderer must load platform fonts");
            assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
            assert!(state.draw(&mut renderer, &model, ""));

            let focus_count = state.settings.focusable().len();
            for _ in 0..focus_count {
                assert!(state.settings_focus_next(false));
                if !state.draw(&mut renderer, &model, "") {
                    assert!(state.draw(&mut renderer, &model, ""));
                }
                if let Some(expected) = state.settings.action_for_focus() {
                    assert!(
                        state
                            .hit_regions()
                            .iter()
                            .any(|(_, action)| *action == expected),
                        "{ui_font_size}px focus {:?} had no painted hit for {expected:?}",
                        state.settings.focused
                    );
                }
            }
        }
    }

    #[test]
    fn increasing_ui_size_reveals_the_resized_stepper_before_hits_are_reused() {
        let mut model = MockModel::mixed();
        model.typography.ui_font_size = 14;
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
            .expect("offscreen renderer must load platform fonts");
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
        assert!(state.draw(&mut renderer, &model, ""));
        state.settings.focused = SettingsFocus::UiFontSizeIncrease;
        state.settings.keyboard = true;

        for ui_font_size in 15..=24 {
            model.typography.ui_font_size = ui_font_size;
            if !state.draw(&mut renderer, &model, "") {
                assert!(state.hit_regions().is_empty());
                assert!(state.draw(&mut renderer, &model, ""));
            }
            assert!(state
                .hit_regions()
                .iter()
                .any(|(_, action)| { *action == HitTarget::SetUiFontSize(ui_font_size - 1) }));
        }
    }

    #[test]
    fn leaving_window_cancels_an_in_progress_tab_drag() {
        let mut state = ShellState {
            pointer: Some((30.0, 20.0)),
            tab_drag: Some(TabDrag {
                from: 0,
                target: 1,
                start_x: 10.0,
                start_y: 20.0,
                current_x: 30.0,
                current_y: 20.0,
                started: true,
            }),
            ..ShellState::default()
        };
        assert!(state.pointer_left());
        assert!(state.pointer.is_none());
        assert!(state.tab_drag.is_none());
        assert!(state.pointer_up(50.0, 20.0).is_none());
    }

    #[test]
    fn tab_drag_animates_neighbor_slide_and_drop_settle() {
        let mut state = ShellState::default();
        state.tab_slots = vec![
            (Rect::new(0.0, 0.0, 100.0, 28.0), 0),
            (Rect::new(104.0, 0.0, 120.0, 28.0), 1),
            (Rect::new(228.0, 0.0, 90.0, 28.0), 2),
        ];
        state.hits = state
            .tab_slots
            .iter()
            .map(|&(rect, idx)| (rect, HitTarget::SelectDocument(idx)))
            .collect();

        assert_eq!(
            state.pointer_down(50.0, 14.0),
            Some(HitTarget::SelectDocument(0))
        );
        assert!(state.pointer_moved(260.0, 14.0));
        assert_eq!(state.tab_drag(), Some((0, 2, true)));
        // Dragged tab follows pointer and clamps within visible tab span (last right - width = 318 - 100 = 218).
        assert_eq!(state.tab_drag_visual_x(), Some((0, 210.0)));
        assert!(state.has_active_animations());

        // Advance a few frames: neighbors 1 and 2 slide left toward -104px.
        assert!(state.step_animations(1.0 / 60.0));
        assert!(state.tab_drag_offset(1) < 0.0);
        assert!(state.tab_drag_offset(2) < 0.0);
        for _ in 0..40 {
            state.step_animations(1.0 / 60.0);
        }
        assert!((state.tab_drag_offset(1) + 104.0).abs() < 1.0);
        assert!((state.tab_drag_offset(2) + 104.0).abs() < 1.0);
        assert!(!state.has_active_animations());

        // Dropping emits ReorderDocument and seeds a settle animation for the dropped tab.
        assert_eq!(
            state.pointer_up(260.0, 14.0),
            Some(HitTarget::ReorderDocument { from: 0, to: 2 })
        );
        assert!(state.has_active_animations());
        assert!(state.tab_drag_offset(0) < 0.0);
        for _ in 0..40 {
            state.step_animations(1.0 / 60.0);
        }
        assert!(!state.has_active_animations());
        assert_eq!(state.tab_drag_offset(0), 0.0);
    }

    #[test]
    fn sidebar_drag_animates_neighbor_slide_and_drop_settle() {
        let mut state = ShellState::default();
        let row_h = crate::layout::ShellMetrics::new(state.settings.ui_font_size).row_height;
        state.sidebar_slots = vec![
            (Rect::new(4.0, 40.0, 180.0, row_h), 0),
            (Rect::new(4.0, 40.0 + row_h, 180.0, row_h), 1),
            (Rect::new(4.0, 40.0 + row_h * 2.0, 180.0, row_h), 2),
        ];
        state.hits = state
            .sidebar_slots
            .iter()
            .map(|&(rect, idx)| (rect, HitTarget::SelectDocument(idx)))
            .collect();

        assert_eq!(
            state.pointer_down(40.0, 40.0 + row_h * 0.5),
            Some(HitTarget::SelectDocument(0))
        );
        assert!(state.pointer_moved(40.0, 40.0 + row_h * 2.2));
        assert_eq!(state.sidebar_drag(), Some((0, 2, true)));
        assert!(state.has_active_animations());

        for _ in 0..40 {
            state.step_animations(1.0 / 60.0);
        }
        assert!((state.sidebar_drag_offset(1) + row_h).abs() < 1.0);
        assert!((state.sidebar_drag_offset(2) + row_h).abs() < 1.0);

        assert_eq!(
            state.pointer_up(40.0, 40.0 + row_h * 2.2),
            Some(HitTarget::ReorderSidebarDocument { from: 0, to: 2 })
        );
        // Dropped note now resides at index 2 and smoothly settles to 0.
        assert!(state.has_active_animations());
        for _ in 0..40 {
            state.step_animations(1.0 / 60.0);
        }
        assert!(!state.has_active_animations());
        assert_eq!(state.sidebar_drag_offset(2), 0.0);
    }

    #[test]
    fn caret_reveal_is_one_shot_and_does_not_override_manual_wheel() {
        let content = (0..80)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks[0].text.clone_from(&content);
        model.documents[0].blocks[0].revision = 2;
        model.editor_text = MockText(content);
        model.editor_revision = 2;
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(79, 7));
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");

        state.request_reveal_caret();
        assert!(state.draw(&mut renderer, &model, "Saved"));
        let revealed = state.scroll_y;
        assert!(revealed > 0.0);
        assert!(state.caret_rect().is_some());

        assert!(state.wheel(120.0));
        let manually_scrolled = state.scroll_y;
        assert!(manually_scrolled < revealed);
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert_eq!(state.scroll_y, manually_scrolled);

        state.request_reveal_caret();
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert!(state.scroll_y > manually_scrolled);
    }
}
