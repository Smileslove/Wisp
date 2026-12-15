// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane Codec & Hash workbench UI (Base64, URL, Unicode, JSON escape, Hex, Hash).

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{CodecToolAction, CodecToolKind, HitTarget, Rect, ShellState, UiModel};

pub(super) fn draw_codec_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let area = layout.editor_viewport;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }

    let view = model.codec_tool_view();
    let toolbar_h = metrics.scale(44.0);
    let toolbar = Rect::new(area.x, area.y, area.w, toolbar_h);
    frame.rect(toolbar, palette.editor_bg);
    frame.rect(
        Rect::new(toolbar.x, toolbar.bottom() - 1.0, toolbar.w, 1.0),
        palette.border,
    );

    let pad_x = metrics.scale(14.0);
    let pill_h = metrics.scale(24.0);
    let pill_y = toolbar.y + (toolbar_h - pill_h) * 0.5;
    let gap = metrics.scale(6.0);
    let group_gap = metrics.scale(14.0);

    let mut x = toolbar.x + pad_x;
    for kind in CodecToolKind::all() {
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            kind.label(),
            view.kind == *kind,
            HitTarget::CodecTool(CodecToolAction::SelectKind(*kind)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }

    if view.kind != CodecToolKind::Hash {
        x += group_gap - gap;
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "编码",
            !view.decode,
            HitTarget::CodecTool(CodecToolAction::SetDecode(false)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "解码",
            view.decode,
            HitTarget::CodecTool(CodecToolAction::SetDecode(true)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
        let _ = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "⇄ 互换",
            false,
            HitTarget::CodecTool(CodecToolAction::Swap),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
    }

    let left_stats = format!("{} 字符", view.input_char_count);
    let right_title = if view.kind == CodecToolKind::Hash {
        "哈希摘要"
    } else if view.decode {
        "解码结果"
    } else {
        "编码结果"
    };
    let right_stats = if view.kind == CodecToolKind::Hash {
        "MD5 / SHA-1 / SHA-256 / SHA-512".to_owned()
    } else {
        format!("{} 字符", view.output_char_count)
    };
    let placeholder = match (view.kind, view.decode) {
        (CodecToolKind::Base64, true) => "在此粘贴 Base64（自动兼容 URL-Safe 与省略 = 填充）…",
        (CodecToolKind::Url, true) => "在此粘贴包含 %E4%B8%AD%E6%96%87 的 URL 编码文本…",
        (CodecToolKind::Unicode, true) => r"在此粘贴包含 \u4e2d\u6587 的 Unicode 转义文本…",
        (CodecToolKind::Hash, _) => "输入任意文本，右侧实时计算 MD5 / SHA-1 / SHA-256 / SHA-512…",
        _ => "在此输入或粘贴文本，右侧实时显示结果…",
    };

    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.codec_tool_output_line(idx);
    let hash_copy = |idx: u8| HitTarget::CodecTool(CodecToolAction::CopyHash(idx));
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title: "输入内容",
            left_stats: &left_stats,
            left_placeholder: placeholder,
            left_lines: model.codec_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: true,
            left_highlights: &[],
            left_paste_target: HitTarget::CodecTool(CodecToolAction::PasteInput),
            left_clear_target: HitTarget::CodecTool(CodecToolAction::ClearInput),
            right_title,
            right_stats: &right_stats,
            right_placeholder: "实时转换结果将显示在这里",
            right_error: view.error,
            right_copy_target: HitTarget::CodecTool(CodecToolAction::CopyOutput),
            right_extra_btn: None,
            right_output_count: model.codec_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: view.hashes,
            hash_copy_target: Some(&hash_copy),
        },
    );
}
