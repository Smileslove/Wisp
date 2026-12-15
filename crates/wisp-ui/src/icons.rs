// SPDX-License-Identifier: GPL-3.0-or-later
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/icons.rs, src/icons/files.rs, and src/icons/settings.rs.
// Modifications: retained the small icon subset used by Wisp, removed Winc
// business-domain icons, and split compound strokes into cacheable groups.

//! Winc line icons used by the notes shell.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::backend::{rounded_outline, Color, Painter, Stroke};
use crate::Rect;

const STROKE: f32 = 1.25;
const CHEVRON_STROKE: f32 = 1.2;
const SIDEBAR_WIDTH: f32 = 16.0;

/// Horizontal slot reserved for Winc's file icons.
pub const FILE_WIDTH: f32 = 12.0;

/// Direction of a chevron icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Points downward.
    Down,
    /// Points right.
    Right,
}

/// Draw Winc's compact chevron.
pub fn chevron(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    size: f32,
    direction: Direction,
    color: Color,
    clip: Rect,
) {
    let angle = match direction {
        Direction::Down => FRAC_PI_2,
        Direction::Right => 0.0,
    };
    let (a, b) = (size / 2.0, size / 4.0);
    let (sin, cos) = angle.sin_cos();
    let turn = |(x, y): (f32, f32)| (cx + x * cos - y * sin, cy + x * sin + y * cos);
    let [p0, p1, p2] = [(-b, -a), (b, 0.0), (-b, a)].map(turn);
    frame.stroke(
        &[
            Stroke::Line(p0.0, p0.1, p1.0, p1.1),
            Stroke::Line(p1.0, p1.1, p2.0, p2.1),
        ],
        CHEVRON_STROKE,
        color,
        clip,
    );
}

/// Draw Winc's plus icon.
pub fn plus(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let h = size / 2.0;
    frame.stroke(
        &[
            Stroke::Line(cx - h, cy, cx + h, cy),
            Stroke::Line(cx, cy - h, cx, cy + h),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's compact close icon.
pub fn close(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let h = size / 2.0;
    frame.stroke(
        &[
            Stroke::Line(cx - h, cy - h, cx + h, cy + h),
            Stroke::Line(cx + h, cy - h, cx - h, cy + h),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's search magnifier.
pub fn search(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let r = 4.5;
    frame.stroke(
        &[
            Stroke::Circle(cx - 1.5, cy - 1.5, r),
            Stroke::Line(cx + 1.8, cy + 1.8, cx + 6.0, cy + 6.0),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's open/closed sidebar icon.
pub fn sidebar(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    open: bool,
    color: Color,
    clip: Rect,
) {
    let (x, y) = (
        (cx - SIDEBAR_WIDTH / 2.0).round() + 0.75,
        (cy - 7.0).round() + 1.0,
    );
    let (w, h) = (SIDEBAR_WIDTH - 1.5, 12.0);
    frame.stroke(&rounded_outline(x, y, w, h, 3.0), STROKE, color, clip);
    let bar_x = x + 5.0 - if open { 0.0 } else { 1.0 };
    let (top, bottom) = if open {
        (y, y + h)
    } else {
        (y + 3.5, y + h - 3.5)
    };
    frame.stroke(
        &[Stroke::Line(bar_x, top, bar_x, bottom)],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's two-page files icon.
pub fn files(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (x, y) = (cx - 6.25, cy - 6.75);
    let r = 2.0;
    let (fx, fy, fw, fh) = (x + 4.0, y + 3.5, 8.5, 10.0);
    frame.stroke(&rounded_outline(fx, fy, fw, fh, r), STROKE, color, clip);
    frame.stroke(
        &[
            Stroke::Line(fx + 2.75, fy + 3.75, fx + fw - 2.75, fy + 3.75),
            Stroke::Line(fx + 2.75, fy + 6.5, fx + fw - 4.0, fy + 6.5),
            Stroke::Arc(x + r, y + r, r, -PI, -FRAC_PI_2),
            Stroke::Line(x + r, y, fx + fw - 3.5, y),
            Stroke::Line(x, y + r, x, fy + fh - 3.5),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's folded-page text-file icon for a note document.
pub fn note(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (w, h, r) = (9.5, 12.0, 3.0);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let (right, bottom, fold) = (x + w, y + h, w * 0.3);
    frame.stroke(
        &[
            Stroke::Arc(x + r, y + r, r, -PI, -FRAC_PI_2),
            Stroke::Line(x + r, y, right - fold, y),
            Stroke::Line(right - fold, y, right, y + fold),
            Stroke::Line(right, y + fold, right, bottom - r),
            Stroke::Arc(right - r, bottom - r, r, 0.0, FRAC_PI_2),
            Stroke::Line(right - r, bottom, x + r, bottom),
            Stroke::Arc(x + r, bottom - r, r, FRAC_PI_2, PI),
            Stroke::Line(x, bottom - r, x, y + r),
            Stroke::Line(right - fold, y, right - fold, y + fold - r),
            Stroke::Arc(right - fold + r, y + fold - r, r, FRAC_PI_2, PI),
            Stroke::Line(right - fold + r, y + fold, right, y + fold),
        ],
        STROKE,
        color,
        clip,
    );
    frame.stroke(
        &[
            Stroke::Line(cx - 2.5, cy - 1.5, cx + 2.5, cy - 1.5),
            Stroke::Line(cx - 2.5, cy + 1.0, cx + 2.5, cy + 1.0),
            Stroke::Line(cx - 2.5, cy + 3.5, cx + 0.75, cy + 3.5),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's half-light/half-dark appearance icon.
pub fn appearance(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    const RING: f32 = 5.5;
    frame.stroke(&[Stroke::Circle(cx, cy, RING)], STROKE, color, clip);
    let half = Rect::new(cx, cy - RING, RING, RING * 2.0).intersect(clip);
    frame.stroke(&[Stroke::Circle(cx, cy, RING / 2.0)], RING, color, half);
}

/// Draw Winc's 14×11 editor category icon: a `</>` code mark.
pub fn code(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    frame.stroke(
        &[
            Stroke::Line(cx - 3.5, cy - 4.0, cx - 7.0, cy),
            Stroke::Line(cx - 7.0, cy, cx - 3.5, cy + 4.0),
            Stroke::Line(cx + 3.5, cy - 4.0, cx + 7.0, cy),
            Stroke::Line(cx + 7.0, cy, cx + 3.5, cy + 4.0),
            Stroke::Line(cx + 1.5, cy - 5.5, cx - 1.5, cy + 5.5),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's 15×11 keyboard category icon.
pub fn keyboard(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let (w, h) = (15.0, 11.0);
    let outline = rounded_outline(cx - w / 2.0, cy - h / 2.0, w, h, 2.5);
    frame.stroke(&outline, STROKE, color, clip);
    for row in 0..2 {
        let y = cy - 2.5 + row as f32 * 2.5;
        for column in 0..4 {
            let x = cx - 4.5 + column as f32 * 3.0;
            frame.rect_clipped(Rect::new(x - 0.75, y - 0.75, 1.5, 1.5), color, 0.5, clip);
        }
    }
    frame.stroke(
        &[Stroke::Line(cx - 3.0, cy + 3.0, cx + 3.0, cy + 3.0)],
        STROKE,
        color,
        clip,
    );
}

/// Draw Winc's compact line-style settings gear.
pub fn gear(frame: &mut Painter<'_, '_>, center: (f32, f32), color: Color, clip: Rect) {
    frame.stroke(&gear_shape(center, (4.6, 6.4, 1.9)), STROKE, color, clip);
}

/// Draw a compact pencil icon for inline rename controls.
pub fn pencil(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    frame.stroke(
        &[
            Stroke::Line(cx - 4.0, cy + 4.0, cx - 2.6, cy + 1.0),
            Stroke::Line(cx - 2.6, cy + 1.0, cx + 2.0, cy - 3.6),
            Stroke::Line(cx + 2.0, cy - 3.6, cx + 3.6, cy - 2.0),
            Stroke::Line(cx + 3.6, cy - 2.0, cx - 1.0, cy + 2.6),
            Stroke::Line(cx - 1.0, cy + 2.6, cx - 4.0, cy + 4.0),
        ],
        1.15,
        color,
        clip,
    );
}

/// Draw a compact checkmark icon for inline confirmation controls.
pub fn check(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    frame.stroke(
        &[
            Stroke::Line(cx - 3.6, cy + 0.2, cx - 1.0, cy + 2.8),
            Stroke::Line(cx - 1.0, cy + 2.8, cx + 4.0, cy - 2.8),
        ],
        1.3,
        color,
        clip,
    );
}

/// Draw a compact overlapping-pages copy icon.
pub fn copy(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let half = size * 0.5;
    let front_x = cx - half * 0.15;
    let front_y = cy - half * 0.15;
    let w = size * 0.62;
    let h = size * 0.72;
    let x0 = front_x - w * 0.5;
    let y0 = front_y - h * 0.5;
    let back_x = x0 + size * 0.24;
    let back_y = y0 + size * 0.22;
    frame.stroke(
        &[
            Stroke::Line(x0, y0, x0 + w, y0),
            Stroke::Line(x0 + w, y0, x0 + w, y0 + h),
            Stroke::Line(x0 + w, y0 + h, x0, y0 + h),
            Stroke::Line(x0, y0 + h, x0, y0),
            Stroke::Line(back_x + w, back_y, back_x + w, back_y + h),
            Stroke::Line(back_x + w, back_y + h, back_x, back_y + h),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw a generic toolbox briefcase icon for the unified Tools workspace switch.
pub fn tools(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let w = 12.0;
    let h = 8.4;
    let x0 = cx - w * 0.5;
    let x1 = cx + w * 0.5;
    let y0 = cy - h * 0.5 + 1.2;
    let y1 = y0 + h;
    let lid_y = y0 + 3.4;
    let handle_w = 4.6;
    let hx0 = cx - handle_w * 0.5;
    let hx1 = cx + handle_w * 0.5;
    let hy0 = y0 - 2.4;
    frame.stroke(
        &[
            // Top handle
            Stroke::Line(hx0, y0, hx0, hy0),
            Stroke::Line(hx0, hy0, hx1, hy0),
            Stroke::Line(hx1, hy0, hx1, y0),
            // Toolbox body
            Stroke::Line(x0, y0, x1, y0),
            Stroke::Line(x1, y0, x1, y1),
            Stroke::Line(x1, y1, x0, y1),
            Stroke::Line(x0, y1, x0, y0),
            // Lid seam & center latch
            Stroke::Line(x0, lid_y, x1, lid_y),
            Stroke::Line(cx - 1.2, lid_y - 1.0, cx - 1.2, lid_y + 1.4),
            Stroke::Line(cx + 1.2, lid_y - 1.0, cx + 1.2, lid_y + 1.4),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw a compact split-compare icon for the Text Diff tool entry.
pub fn diff(frame: &mut Painter<'_, '_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let w = 11.0;
    let h = 10.0;
    let x0 = cx - w * 0.5;
    let y0 = cy - h * 0.5;
    let x1 = x0 + w;
    let y1 = y0 + h;
    frame.stroke(
        &[
            // Outer frame
            Stroke::Line(x0, y0, x1, y0),
            Stroke::Line(x1, y0, x1, y1),
            Stroke::Line(x1, y1, x0, y1),
            Stroke::Line(x0, y1, x0, y0),
            // Center vertical split
            Stroke::Line(cx, y0, cx, y1),
            // Left & right diff indicator dashes
            Stroke::Line(x0 + 2.0, cy - 1.8, cx - 1.8, cy - 1.8),
            Stroke::Line(cx + 1.8, cy + 1.8, x1 - 2.0, cy + 1.8),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw a thumbtack/pin icon for toggling window always-on-top.
/// Upright when pinned; tilted 35 degrees when unpinned.
pub fn pin(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    pinned: bool,
    color: Color,
    clip: Rect,
) {
    let angle = if pinned { 0.0_f32 } else { 0.62_f32 };
    let (sin, cos) = angle.sin_cos();
    let turn = |(x, y): (f32, f32)| (cx + x * cos - y * sin, cy + x * sin + y * cos);
    let top_l = turn((-2.8, -5.0));
    let top_r = turn((2.8, -5.0));
    let neck_l = turn((-2.0, -1.2));
    let neck_r = turn((2.0, -1.2));
    let head_l = turn((-4.2, 1.2));
    let head_r = turn((4.2, 1.2));
    let stem_top = turn((0.0, 1.2));
    let stem_tip = turn((0.0, 5.6));
    frame.stroke(
        &[
            Stroke::Line(top_l.0, top_l.1, top_r.0, top_r.1),
            Stroke::Line(top_l.0, top_l.1, neck_l.0, neck_l.1),
            Stroke::Line(top_r.0, top_r.1, neck_r.0, neck_r.1),
            Stroke::Line(neck_l.0, neck_l.1, head_l.0, head_l.1),
            Stroke::Line(neck_r.0, neck_r.1, head_r.0, head_r.1),
            Stroke::Line(head_l.0, head_l.1, head_r.0, head_r.1),
            Stroke::Line(stem_top.0, stem_top.1, stem_tip.0, stem_tip.1),
        ],
        STROKE,
        color,
        clip,
    );
}

/// Draw a compact padlock icon (closed when `locked`, open shackle when unlocked).
pub fn lock(
    frame: &mut Painter<'_, '_>,
    (cx, cy): (f32, f32),
    size: f32,
    locked: bool,
    color: Color,
    clip: Rect,
) {
    let s = (size / 12.0).clamp(0.75, 1.35);
    let bw = 4.2 * s;
    let body_top = cy - 0.6 * s;
    let body_bot = cy + 4.8 * s;
    let shackle_w = 2.6 * s;
    let shackle_top = cy - 4.6 * s;
    let right_foot_y = if locked { body_top } else { cy - 2.3 * s };
    frame.stroke(
        &[
            // Lock body rectangle
            Stroke::Line(cx - bw, body_top, cx + bw, body_top),
            Stroke::Line(cx + bw, body_top, cx + bw, body_bot),
            Stroke::Line(cx + bw, body_bot, cx - bw, body_bot),
            Stroke::Line(cx - bw, body_bot, cx - bw, body_top),
            // Shackle arch
            Stroke::Line(cx - shackle_w, body_top, cx - shackle_w, shackle_top),
            Stroke::Line(cx - shackle_w, shackle_top, cx + shackle_w, shackle_top),
            Stroke::Line(cx + shackle_w, shackle_top, cx + shackle_w, right_foot_y),
        ],
        STROKE,
        color,
        clip,
    );
}

fn gear_shape((cx, cy): (f32, f32), (root, tip, hub): (f32, f32, f32)) -> [Stroke; 33] {
    let step = PI / 4.0;
    let (base, top) = (step * 0.3, step * 0.17);
    let at = |angle: f32, radius: f32| (cx + radius * angle.cos(), cy + radius * angle.sin());
    let points: [(f32, f32); 32] = std::array::from_fn(|index| {
        let angle = (index / 4) as f32 * step;
        match index % 4 {
            0 => at(angle - base, root),
            1 => at(angle - top, tip),
            2 => at(angle + top, tip),
            _ => at(angle + base, root),
        }
    });
    std::array::from_fn(|index| match points.get(index) {
        Some(&point) => {
            let next = points[(index + 1) % points.len()];
            Stroke::Line(point.0, point.1, next.0, next.1)
        }
        None => Stroke::Circle(cx, cy, hub),
    })
}
