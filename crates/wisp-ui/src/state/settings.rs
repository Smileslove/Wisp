// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings modal state, focus traversal, font picker filtering, and row metrics.

use crate::layout::ShellMetrics;
use crate::theme::AppearanceMode;
use crate::{
    font_catalog, EditorOptions, HitTarget, IndentStyle, Rect, SettingsChoice, SettingsPage,
    ThemeMode as PublicThemeMode, WindowOptions,
};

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

/// Known Chinese localized aliases for common system and CJK font families.
pub(crate) fn chinese_font_alias(name: &str) -> Option<&'static str> {
    match name {
        "PingFang SC" => Some("苹方-简"),
        "PingFang TC" => Some("苹方-繁"),
        "PingFang HK" => Some("苹方-港"),
        "Hiragino Sans GB" => Some("冬青黑体简体中文"),
        "Heiti SC" => Some("黑体-简"),
        "Heiti TC" => Some("黑体-繁"),
        "Songti SC" => Some("宋体-简"),
        "Songti TC" => Some("宋体-繁"),
        "Kaiti SC" => Some("楷体-简"),
        "Kaiti TC" => Some("楷体-繁"),
        "STSong" => Some("华文宋体"),
        "STHeiti" => Some("华文黑体"),
        "STKaiti" => Some("华文楷体"),
        "STFangsong" => Some("华文仿宋"),
        "STZhongsong" => Some("华文中宋"),
        "STXingkai" => Some("华文行楷"),
        "STXinwei" => Some("华文新魏"),
        "STLiti" => Some("华文隶书"),
        "Yuanti SC" => Some("圆体-简"),
        "Microsoft YaHei" | "Microsoft YaHei UI" => Some("微软雅黑"),
        "Microsoft JhengHei" | "Microsoft JhengHei UI" => Some("微软正黑体"),
        "SimSun" => Some("宋体"),
        "NSimSun" => Some("新宋体"),
        "SimHei" => Some("黑体"),
        "KaiTi" => Some("楷体"),
        "FangSong" => Some("仿宋"),
        "DengXian" => Some("等线"),
        "Noto Sans CJK SC" | "Noto Sans SC" => Some("思源黑体 简体"),
        "Noto Sans CJK TC" | "Noto Sans TC" => Some("思源黑体 繁体"),
        "Noto Serif CJK SC" | "Noto Serif SC" => Some("思源宋体 简体"),
        "Noto Serif CJK TC" | "Noto Serif TC" => Some("思源宋体 繁体"),
        "Source Han Sans SC" | "Source Han Sans CN" => Some("思源黑体"),
        "Source Han Serif SC" | "Source Han Serif CN" => Some("思源宋体"),
        "LXGW WenKai" | "LXGW WenKai Mono" => Some("霞鹜文楷"),
        "Sarasa Mono SC" | "Sarasa Gothic SC" => Some("更纱黑体"),
        "WenQuanYi Micro Hei" => Some("文泉驿微米黑"),
        "WenQuanYi Zen Hei" => Some("文泉驿正黑"),
        _ => None,
    }
}

/// Format a font family name alongside its Chinese alias when available.
pub(crate) fn format_font_display_name(name: &str) -> std::borrow::Cow<'_, str> {
    match chinese_font_alias(name) {
        Some(alias) => std::borrow::Cow::Owned(format!("{alias} ({name})")),
        None => std::borrow::Cow::Borrowed(name),
    }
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
    } else {
        let alias = chinese_font_alias(item.name).unwrap_or("");
        if item.monospace {
            text_matches_settings_query(query, &[item.name, alias, "等宽 monospace"])
        } else {
            text_matches_settings_query(query, &[item.name, alias])
        }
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
pub(super) struct FocusSnapshot {
    pub(super) editor: bool,
    pub(super) search: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ChoiceReturn {
    pub(super) focused: SettingsFocus,
    pub(super) search_focused: bool,
    pub(super) query_all_selected: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FontPickerState {
    pub(crate) query: String,
    pub(crate) query_all_selected: bool,
    pub(crate) selected_name: Option<&'static str>,
    pub(super) preferred_name: Option<&'static str>,
    pub(crate) scroll_row: usize,
    pub(crate) items: Vec<FontChoiceItem>,
    pub(super) catalog_loaded: bool,
    pub(super) reconcile_current_when_catalog_ready: bool,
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
    pub(super) choice_return: Option<ChoiceReturn>,
    pub(super) before: FocusSnapshot,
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
    pub(super) fn metrics(&self) -> ShellMetrics {
        ShellMetrics::new(self.ui_font_size)
    }

    pub(super) fn is_font_choice(choice: SettingsChoice) -> bool {
        matches!(choice, SettingsChoice::EditorFont | SettingsChoice::UiFont)
    }

    pub(super) fn active_font_choice(&self) -> Option<SettingsChoice> {
        self.choice.filter(|choice| Self::is_font_choice(*choice))
    }

    pub(super) fn current_family(&self, choice: SettingsChoice) -> &str {
        match choice {
            SettingsChoice::EditorFont => &self.editor_font_family,
            SettingsChoice::UiFont => &self.ui_font_family,
            SettingsChoice::Indent => "",
        }
    }

    pub(super) fn current_static_family(&self, choice: SettingsChoice) -> Option<&'static str> {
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

    pub(super) fn remember_choice_return(&mut self) {
        if self.choice_return.is_none() {
            self.choice_return = Some(ChoiceReturn {
                focused: self.focused,
                search_focused: self.search_focused,
                query_all_selected: self.query_all_selected,
            });
        }
    }

    pub(super) fn open_choice(&mut self, choice: SettingsChoice) {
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

    pub(super) fn close_choice(&mut self) {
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

    pub(super) fn picker_visible_rows(&self) -> usize {
        font_picker_visible_rows(self.last_card.h, self.ui_font_size)
    }

    pub(super) fn normalize_font_picker_selection(&mut self) {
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

    pub(super) fn rebuild_font_picker_items(&mut self, query_changed: bool) {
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

    pub(super) fn refresh_font_picker_catalog(&mut self) {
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

    pub(super) fn reveal_font_picker_selection(&mut self) {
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

    pub(super) fn scroll_font_picker(&mut self, delta_y: f32) -> bool {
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

    pub(super) fn focusable(&self) -> Vec<SettingsFocus> {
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

    pub(super) fn action_for_focus(&self) -> Option<HitTarget> {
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

    pub(super) fn focus_for_action(&mut self, action: HitTarget) {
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

    pub(super) fn focused_setting(&self) -> Option<SettingKind> {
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
    pub(super) fn focused_row_content_bounds(&self) -> Option<(f32, f32)> {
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

    pub(super) fn reveal_keyboard_focus(&mut self) -> bool {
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
