// SPDX-License-Identifier: GPL-3.0-or-later

//! Modal dialog for the in-app updater and post-upgrade What's New release notes.

use crate::backend::{Color, FontKind, Painter};
use crate::components::common::{
    center, centered_baseline, draw_elided, draw_hover, draw_outline, hovered,
};
use crate::components::DrawOutput;
use crate::icons;
use crate::layout::RADIUS_ROW;
use crate::theme::Palette;
use crate::{
    HitTarget, Rect, ShellState, UiModel, UpdateAction, UpdateModalMode, UpdateStatusKind,
};

const MODAL_MAX_WIDTH: f32 = 540.0;
const MODAL_MAX_HEIGHT: f32 = 430.0;
const MODAL_MARGIN: f32 = 28.0;
const MODAL_RADIUS: f32 = 12.0;

pub(super) fn draw_update_modal(
    frame: &mut Painter<'_, '_>,
    window: Rect,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let view = model.update_view();
    if !view.modal_open {
        return;
    }

    let metrics = crate::layout::ShellMetrics::new(state.settings.ui_font_size);
    let backdrop = Color::hex(0x000000).alpha(0.5);
    frame.rect(window, backdrop);

    let card_w = (window.w - MODAL_MARGIN * 2.0).clamp(280.0, metrics.scale(MODAL_MAX_WIDTH));
    let card_h = (window.h - MODAL_MARGIN * 2.0).clamp(220.0, metrics.scale(MODAL_MAX_HEIGHT));
    let card = Rect::new(
        (window.x + (window.w - card_w) * 0.5).round(),
        (window.y + (window.h - card_h) * 0.5).round(),
        card_w,
        card_h,
    );
    // Register backdrop close hits strictly outside the card.
    let close_target = HitTarget::Update(UpdateAction::CloseModal);
    output.hits.push((
        Rect::new(window.x, window.y, window.w, (card.y - window.y).max(0.0)),
        close_target,
    ));
    output.hits.push((
        Rect::new(
            window.x,
            card.bottom(),
            window.w,
            (window.bottom() - card.bottom()).max(0.0),
        ),
        close_target,
    ));
    output.hits.push((
        Rect::new(window.x, card.y, (card.x - window.x).max(0.0), card.h),
        close_target,
    ));
    output.hits.push((
        Rect::new(
            card.right(),
            card.y,
            (window.right() - card.right()).max(0.0),
            card.h,
        ),
        close_target,
    ));
    let radius = metrics.scale(MODAL_RADIUS);
    frame.rounded(card, palette.editor_bg, radius);
    draw_outline(frame, card, palette.border, radius, window);

    let pad_x = metrics.scale(20.0);
    let header_h = metrics.scale(52.0);
    let header = Rect::new(card.x, card.y, card.w, header_h);
    frame.rect(
        Rect::new(card.x, header.bottom() - 1.0, card.w, 1.0),
        palette.border,
    );

    let title_text = match view.modal_mode {
        UpdateModalMode::WhatsNew => format!("Wisp v{} 更新日志", view.current_version),
        UpdateModalMode::Updates => match view.status {
            UpdateStatusKind::Available => {
                if let Some(ver) = view.latest_version {
                    format!("发现新版本 v{ver}")
                } else {
                    "发现新版本".to_owned()
                }
            }
            UpdateStatusKind::ReadyToRestart => {
                if let Some(ver) = view.latest_version {
                    format!("v{ver} 已准备就绪")
                } else {
                    "更新已准备就绪".to_owned()
                }
            }
            _ => format!("软件更新 · v{}", view.current_version),
        },
    };
    let close_size = metrics.scale(28.0);
    let close_rect = Rect::new(
        card.right() - pad_x - close_size,
        header.y + (header_h - close_size) * 0.5,
        close_size,
        close_size,
    );
    draw_hover(frame, close_rect, state, palette, RADIUS_ROW);
    icons::close(
        frame,
        center(close_rect),
        metrics.scale(8.0),
        palette.text_muted,
        header,
    );
    output
        .hits
        .push((close_rect, HitTarget::Update(UpdateAction::CloseModal)));

    let title_baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size + 1.0, header);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.ui_font_size + 1.0,
        card.x + pad_x,
        title_baseline,
        &title_text,
        (close_rect.x - card.x - pad_x - metrics.scale(10.0)).max(0.0),
        palette.text,
        header,
    );

    let footer_h = metrics.scale(54.0);
    let footer = Rect::new(card.x, card.bottom() - footer_h, card.w, footer_h);
    frame.rect(Rect::new(card.x, footer.y, card.w, 1.0), palette.border);

    // Status banner + optional download progress bar
    let mut body_top = header.bottom() + metrics.scale(12.0);
    if !view.status_message.is_empty() {
        let banner_h = if view.status == UpdateStatusKind::Downloading {
            metrics.scale(48.0)
        } else {
            metrics.scale(34.0)
        };
        let banner = Rect::new(
            card.x + pad_x,
            body_top,
            (card.w - pad_x * 2.0).max(0.0),
            banner_h,
        );
        let banner_border = match view.status {
            UpdateStatusKind::Error => palette.error,
            UpdateStatusKind::Available | UpdateStatusKind::ReadyToRestart => palette.accent,
            _ => palette.border,
        };
        frame.rect_clipped(banner, palette.group_bg, metrics.scale(6.0), card);
        draw_outline(frame, banner, banner_border, metrics.scale(6.0), card);

        let text_row = Rect::new(
            banner.x + metrics.scale(12.0),
            banner.y + metrics.scale(4.0),
            (banner.w - metrics.scale(24.0)).max(0.0),
            metrics.scale(24.0),
        );
        let msg_color = if view.status == UpdateStatusKind::Error {
            palette.error
        } else {
            palette.text
        };
        let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, text_row);
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_small,
            text_row.x,
            baseline,
            view.status_message,
            text_row.w,
            msg_color,
            banner,
        );

        if view.status == UpdateStatusKind::Downloading {
            let track = Rect::new(
                banner.x + metrics.scale(12.0),
                banner.bottom() - metrics.scale(12.0),
                (banner.w - metrics.scale(24.0)).max(0.0),
                metrics.scale(5.0),
            );
            frame.rect_clipped(track, palette.border, metrics.scale(2.5), banner);
            let ratio = view
                .total_bytes
                .filter(|&t| t > 0)
                .map(|t| (view.downloaded_bytes as f32 / t as f32).clamp(0.04, 1.0))
                .unwrap_or(0.35);
            let fill = Rect::new(track.x, track.y, track.w * ratio, track.h);
            frame.rect_clipped(fill, palette.accent, metrics.scale(2.5), banner);
        }
        body_top = banner.bottom() + metrics.scale(10.0);
    }

    // Scrollable release notes body
    let body = Rect::new(
        card.x + pad_x,
        body_top,
        (card.w - pad_x * 2.0).max(0.0),
        (footer.y - body_top - metrics.scale(10.0)).max(0.0),
    );
    let line_h = metrics.scale(22.0);
    let content_h = view.notes_lines.len() as f32 * line_h + metrics.scale(8.0);
    output.max_update_scroll_y = (content_h - body.h).max(0.0);
    output.update_modal_open = true;
    let scroll_y = state.update_scroll_y.clamp(0.0, output.max_update_scroll_y);

    if body.h > 8.0 {
        let mut y = body.y - scroll_y;
        for line in view.notes_lines {
            let row = Rect::new(body.x, y, body.w, line_h);
            if row.bottom() >= body.y && row.y <= body.bottom() && !line.is_empty() {
                let is_heading = line.starts_with('▸') || line.starts_with('■');
                let color = if is_heading {
                    palette.accent
                } else {
                    palette.text
                };
                let font_size = if is_heading {
                    metrics.ui_font_size
                } else {
                    metrics.ui_font_small
                };
                let baseline = centered_baseline(frame, FontKind::Ui, font_size, row);
                draw_elided(
                    frame,
                    FontKind::Ui,
                    font_size,
                    row.x,
                    baseline,
                    line,
                    row.w,
                    color,
                    body,
                );
            }
            y += line_h;
        }
    }

    // Footer buttons (right-aligned primary & secondary actions)
    let btn_h = metrics.scale(30.0);
    let btn_y = footer.y + (footer_h - btn_h) * 0.5;
    let gap = metrics.scale(8.0);
    let mut rx = footer.right() - pad_x;

    match view.modal_mode {
        UpdateModalMode::WhatsNew => {
            rx = draw_modal_button(
                frame,
                rx,
                btn_y,
                btn_h,
                "知道了",
                true,
                HitTarget::Update(UpdateAction::CloseModal),
                footer,
                &metrics,
                state,
                palette,
                output,
            ) - gap;
            let _ = draw_modal_button(
                frame,
                rx,
                btn_y,
                btn_h,
                "检查更新",
                false,
                HitTarget::Update(UpdateAction::CheckNow),
                footer,
                &metrics,
                state,
                palette,
                output,
            );
        }
        UpdateModalMode::Updates => match view.status {
            UpdateStatusKind::Available => {
                if view.can_download {
                    rx = draw_modal_button(
                        frame,
                        rx,
                        btn_y,
                        btn_h,
                        "下载并安装",
                        true,
                        HitTarget::Update(UpdateAction::DownloadAndInstall),
                        footer,
                        &metrics,
                        state,
                        palette,
                        output,
                    ) - gap;
                }
                rx = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "浏览器打开",
                    !view.can_download,
                    HitTarget::Update(UpdateAction::OpenReleasePage),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                ) - gap;
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "忽略此版本",
                    false,
                    HitTarget::Update(UpdateAction::SkipVersion),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
            UpdateStatusKind::Downloading => {
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "取消下载",
                    false,
                    HitTarget::Update(UpdateAction::CancelDownload),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
            UpdateStatusKind::ReadyToRestart => {
                rx = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "立即重启并更新",
                    true,
                    HitTarget::Update(UpdateAction::RestartToApply),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                ) - gap;
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "稍后",
                    false,
                    HitTarget::Update(UpdateAction::CloseModal),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
            UpdateStatusKind::ManualInstallReady => {
                rx = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "打开安装包目录",
                    true,
                    HitTarget::Update(UpdateAction::OpenDownloadedArchive),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                ) - gap;
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "浏览器打开",
                    false,
                    HitTarget::Update(UpdateAction::OpenReleasePage),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
            UpdateStatusKind::Checking | UpdateStatusKind::Verifying => {
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "关闭",
                    false,
                    HitTarget::Update(UpdateAction::CloseModal),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
            UpdateStatusKind::Idle | UpdateStatusKind::UpToDate | UpdateStatusKind::Error => {
                rx = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "重新检查",
                    true,
                    HitTarget::Update(UpdateAction::CheckNow),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                ) - gap;
                if view.status == UpdateStatusKind::Error {
                    rx = draw_modal_button(
                        frame,
                        rx,
                        btn_y,
                        btn_h,
                        "前往 Release 页面",
                        false,
                        HitTarget::Update(UpdateAction::OpenReleasePage),
                        footer,
                        &metrics,
                        state,
                        palette,
                        output,
                    ) - gap;
                } else {
                    rx = draw_modal_button(
                        frame,
                        rx,
                        btn_y,
                        btn_h,
                        "当前版本日志",
                        false,
                        HitTarget::Update(UpdateAction::OpenWhatsNew),
                        footer,
                        &metrics,
                        state,
                        palette,
                        output,
                    ) - gap;
                }
                let _ = draw_modal_button(
                    frame,
                    rx,
                    btn_y,
                    btn_h,
                    "关闭",
                    false,
                    HitTarget::Update(UpdateAction::CloseModal),
                    footer,
                    &metrics,
                    state,
                    palette,
                    output,
                );
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_modal_button(
    frame: &mut Painter<'_, '_>,
    right_x: f32,
    y: f32,
    h: f32,
    label: &str,
    primary: bool,
    target: HitTarget,
    clip: Rect,
    metrics: &crate::layout::ShellMetrics,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) -> f32 {
    let font_size = metrics.ui_font_small;
    let pad_x = metrics.scale(14.0);
    let text_w = frame.measure(FontKind::Ui, font_size, label);
    let w = text_w + pad_x * 2.0;
    let rect = Rect::new(right_x - w, y, w, h);
    let is_hovered = hovered(state, rect.intersect(clip));
    let bg = if primary {
        palette.selected
    } else if is_hovered {
        palette.hover
    } else {
        palette.group_bg
    };
    let border = if primary {
        palette.accent
    } else {
        palette.border
    };
    let fg = if primary {
        palette.accent
    } else if is_hovered {
        palette.text
    } else {
        palette.text_muted
    };
    let radius = metrics.scale(RADIUS_ROW);
    frame.rect_clipped(rect, bg, radius, clip);
    draw_outline(frame, rect, border, radius, clip);
    let baseline = centered_baseline(frame, FontKind::Ui, font_size, rect);
    frame.text(
        FontKind::Ui,
        font_size,
        rect.x + pad_x,
        baseline,
        label,
        fg,
        clip,
    );
    output.hits.push((rect.intersect(clip), target));
    rect.x
}
