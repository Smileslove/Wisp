// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure-Rust Mermaid diagram layout and CPU vector painting for Wisp Markdown live preview.
//!
//! Parsing reuses WinC's pure-Rust Mermaid parser (`parser/`), while layout and
//! painting use Wisp's encapsulated `Painter` primitives so `cpui_render` never
//! leaks past `crates/wisp-ui/src/backend/`.

pub(crate) mod parser;

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::geometry::Rect;
use crate::theme::Palette;

use parser::{
    Class, Diagram, Dir, Er, Flow, Gantt, Git, Head, Line, Mindmap, Pie, Sequence, Shape,
};

const MAX_CACHE_ENTRIES: usize = 64;
const MAX_DIAGRAM_HEIGHT: f32 = 420.0;
const MIN_DIAGRAM_HEIGHT: f32 = 84.0;
const CARD_PAD_X: f32 = 16.0;
const CARD_PAD_Y: f32 = 14.0;

/// Cached, parsed Mermaid diagram ready to measure and paint.
#[derive(Debug, Clone)]
pub(crate) struct PreparedMermaid {
    pub(crate) diagram: Arc<Diagram>,
    pub(crate) height: f32,
    pub(crate) font_size: f32,
}

#[derive(Default)]
struct MermaidCacheState {
    entries: HashMap<u64, Option<Arc<Diagram>>>,
    order: VecDeque<u64>,
}

type MermaidCache = Mutex<MermaidCacheState>;

fn parse_cached(source: &str) -> Option<Arc<Diagram>> {
    static CACHE: OnceLock<MermaidCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(MermaidCacheState::default()));
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    let key = hasher.finish();

    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.entries.get(&key) {
            return hit.clone();
        }
    }

    let parsed = match parser::parse(source) {
        Some(Diagram::Unsupported(_)) | None => None,
        Some(other) => Some(Arc::new(other)),
    };

    if let Ok(mut guard) = cache.lock() {
        while guard.entries.len() >= MAX_CACHE_ENTRIES {
            if let Some(oldest) = guard.order.pop_front() {
                guard.entries.remove(&oldest);
            } else {
                break;
            }
        }
        guard.order.push_back(key);
        guard.entries.insert(key, parsed.clone());
    }
    parsed
}

/// Parse and measure a Mermaid source block for the given viewport width.
///
/// Returns `None` for empty or unsupported diagrams so the caller falls back
/// to syntax-highlighted source code cleanly.
pub(crate) fn prepare_mermaid(
    source: &str,
    max_width: f32,
    base_font: f32,
) -> Option<PreparedMermaid> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }
    let diagram = parse_cached(trimmed)?;
    let font_size = (base_font * 0.85).clamp(10.0, 14.0);
    let avail_w = max_width.clamp(180.0, 760.0);
    let natural_h = estimate_diagram_height(&diagram, avail_w, font_size);
    let height = natural_h.clamp(MIN_DIAGRAM_HEIGHT, MAX_DIAGRAM_HEIGHT);
    Some(PreparedMermaid {
        diagram,
        height,
        font_size,
    })
}

fn estimate_diagram_height(diagram: &Diagram, avail_w: f32, font_size: f32) -> f32 {
    let row_h = (font_size * 1.9).max(24.0);
    match diagram {
        Diagram::Flow(flow) => {
            if flow.nodes.is_empty() {
                return MIN_DIAGRAM_HEIGHT;
            }
            let (ranks, max_in_rank) = assign_flow_ranks(flow);
            let num_ranks = ranks.iter().copied().max().unwrap_or(0) + 1;
            let horizontal = matches!(flow.dir, Dir::Right | Dir::Left);
            if horizontal {
                CARD_PAD_Y * 2.0 + (max_in_rank as f32) * (row_h + 22.0) + 12.0
            } else {
                CARD_PAD_Y * 2.0 + (num_ranks as f32) * (row_h + 34.0)
            }
        }
        Diagram::Sequence(seq) => {
            let steps = seq.events.len().max(1);
            CARD_PAD_Y * 2.0 + row_h * 2.0 + (steps as f32) * (font_size * 2.3).max(26.0) + 16.0
        }
        Diagram::Pie(pie) => {
            let title_h = if pie.title.is_some() { 26.0 } else { 0.0 };
            let rows = pie.slices.len().max(1);
            CARD_PAD_Y * 2.0 + title_h + (rows as f32) * 26.0 + 16.0
        }
        Diagram::Class(class) => {
            let cols = (avail_w / 180.0).floor().max(1.0) as usize;
            let rows = class.classes.len().max(1).div_ceil(cols);
            let max_members = class
                .classes
                .iter()
                .map(|c| c.attributes.len() + c.methods.len())
                .max()
                .unwrap_or(1)
                .min(6);
            let card_h = 34.0 + (max_members as f32) * (font_size * 1.35);
            CARD_PAD_Y * 2.0 + (rows as f32) * (card_h + 26.0)
        }
        Diagram::Er(er) => {
            let cols = (avail_w / 190.0).floor().max(1.0) as usize;
            let rows = er.entities.len().max(1).div_ceil(cols);
            let max_attrs = er
                .entities
                .iter()
                .map(|e| e.attributes.len())
                .max()
                .unwrap_or(1)
                .min(6);
            let card_h = 32.0 + (max_attrs as f32) * (font_size * 1.35);
            CARD_PAD_Y * 2.0 + (rows as f32) * (card_h + 26.0)
        }
        Diagram::Mindmap(map) => {
            let leaves = count_mind_leaves(map, 0).max(1);
            CARD_PAD_Y * 2.0 + (leaves as f32) * (row_h + 10.0)
        }
        Diagram::Git(git) => {
            let branches = git.branches.len().max(1);
            CARD_PAD_Y * 2.0 + (branches as f32) * 32.0 + 24.0
        }
        Diagram::Gantt(gantt) => {
            let title_h = if gantt.title.is_some() { 26.0 } else { 0.0 };
            let tasks = gantt.tasks.len().max(1);
            CARD_PAD_Y * 2.0 + title_h + 24.0 + (tasks as f32) * 26.0
        }
        Diagram::Unsupported(_) => MIN_DIAGRAM_HEIGHT,
    }
}

/// Paint a prepared Mermaid diagram inside `rect`, clipped to `clip`.
pub(crate) fn paint_mermaid(
    frame: &mut Painter<'_, '_>,
    prepared: &PreparedMermaid,
    rect: Rect,
    palette: &Palette,
    clip: Rect,
) {
    let visible = rect.intersect(clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    let inner = Rect::new(
        rect.x + CARD_PAD_X,
        rect.y + CARD_PAD_Y,
        (rect.w - CARD_PAD_X * 2.0).max(20.0),
        (rect.h - CARD_PAD_Y * 2.0).max(20.0),
    );
    let font = prepared.font_size;

    match prepared.diagram.as_ref() {
        Diagram::Flow(flow) => paint_flow(frame, flow, inner, font, palette, visible),
        Diagram::Sequence(seq) => paint_sequence(frame, seq, inner, font, palette, visible),
        Diagram::Pie(pie) => paint_pie(frame, pie, inner, font, palette, visible),
        Diagram::Class(class) => paint_class(frame, class, inner, font, palette, visible),
        Diagram::Er(er) => paint_er(frame, er, inner, font, palette, visible),
        Diagram::Mindmap(map) => paint_mindmap(frame, map, inner, font, palette, visible),
        Diagram::Git(git) => paint_git(frame, git, inner, font, palette, visible),
        Diagram::Gantt(gantt) => paint_gantt(frame, gantt, inner, font, palette, visible),
        Diagram::Unsupported(_) => {}
    }
}

fn accent_series(palette: &Palette) -> [Color; 6] {
    [
        palette.accent,
        palette.syntax[2],
        palette.syntax[3],
        palette.syntax[1],
        palette.syntax[5],
        palette.syntax[4],
    ]
}

fn assign_flow_ranks(flow: &Flow) -> (Vec<usize>, usize) {
    let n = flow.nodes.len();
    if n == 0 {
        return (Vec::new(), 0);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for edge in &flow.edges {
        if edge.from < n && edge.to < n && edge.from != edge.to {
            adj[edge.from].push(edge.to);
            indeg[edge.to] += 1;
        }
    }
    let mut ranks = vec![0usize; n];
    let mut queue = VecDeque::new();
    for (i, &deg) in indeg.iter().enumerate() {
        if deg == 0 {
            queue.push_back(i);
        }
    }
    if queue.is_empty() {
        queue.push_back(0);
    }
    let mut visited = 0usize;
    while let Some(u) = queue.pop_front() {
        visited += 1;
        if visited > n * 4 {
            break;
        }
        for &v in &adj[u] {
            if ranks[v] <= ranks[u] && ranks[u] < n {
                ranks[v] = ranks[u] + 1;
            }
            if indeg[v] > 0 {
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    queue.push_back(v);
                }
            }
        }
    }
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for &r in &ranks {
        *counts.entry(r).or_insert(0) += 1;
    }
    let max_in_rank = counts.values().copied().max().unwrap_or(1);
    (ranks, max_in_rank)
}

fn paint_flow(
    frame: &mut Painter<'_, '_>,
    flow: &Flow,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let n = flow.nodes.len();
    if n == 0 {
        return;
    }
    let (mut ranks, _) = assign_flow_ranks(flow);
    let max_rank = ranks.iter().copied().max().unwrap_or(0);
    if matches!(flow.dir, Dir::Up | Dir::Left) {
        for r in &mut ranks {
            *r = max_rank.saturating_sub(*r);
        }
    }

    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for (idx, &r) in ranks.iter().enumerate() {
        layers[r].push(idx);
    }
    let horizontal = matches!(flow.dir, Dir::Right | Dir::Left);
    let layer_count = layers.len().max(1);

    let mut rects = vec![Rect::new(0.0, 0.0, 0.0, 0.0); n];
    if horizontal {
        let col_w = (inner.w / layer_count as f32).max(56.0);
        for (col, members) in layers.iter().enumerate() {
            let count = members.len().max(1);
            let cell_h = (inner.h / count as f32).max(28.0);
            for (row, &node_idx) in members.iter().enumerate() {
                let label = node_display_label(&flow.nodes[node_idx].label);
                let text_w = frame.measure(FontKind::Ui, font, &label);
                let w = (text_w + 20.0).clamp(44.0, (col_w - 18.0).max(44.0));
                let h = (font * 1.9).clamp(24.0, (cell_h - 10.0).max(24.0));
                let cx = inner.x + col as f32 * col_w + col_w * 0.5;
                let cy = inner.y + row as f32 * cell_h + cell_h * 0.5;
                rects[node_idx] = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);
            }
        }
    } else {
        let row_h = (inner.h / layer_count as f32).max(36.0);
        for (row, members) in layers.iter().enumerate() {
            let count = members.len().max(1);
            let cell_w = (inner.w / count as f32).max(56.0);
            for (col, &node_idx) in members.iter().enumerate() {
                let label = node_display_label(&flow.nodes[node_idx].label);
                let text_w = frame.measure(FontKind::Ui, font, &label);
                let w = (text_w + 22.0).clamp(48.0, (cell_w - 14.0).max(48.0));
                let h = (font * 1.9).clamp(24.0, (row_h - 16.0).max(24.0));
                let cx = inner.x + col as f32 * cell_w + cell_w * 0.5;
                let cy = inner.y + row as f32 * row_h + row_h * 0.5;
                rects[node_idx] = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);
            }
        }
    }

    // Draw subgraph frames behind nodes.
    let sub_fill = palette.group_bg.alpha(0.45);
    for sg in &flow.groups {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &idx in &sg.members {
            if let Some(r) = rects.get(idx) {
                min_x = min_x.min(r.x);
                min_y = min_y.min(r.y);
                max_x = max_x.max(r.right());
                max_y = max_y.max(r.bottom());
            }
        }
        if min_x.is_finite() {
            let box_rect = Rect::new(
                min_x - 8.0,
                min_y - 18.0,
                (max_x - min_x) + 16.0,
                (max_y - min_y) + 26.0,
            );
            frame.rect_clipped(box_rect, sub_fill, 6.0, clip);
            draw_rect_border(frame, box_rect, 1.0, palette.border, clip);
            if !sg.title.is_empty() {
                draw_text_left(
                    frame,
                    &sg.title,
                    box_rect.x + 6.0,
                    box_rect.y + 2.0,
                    (font - 1.5).max(9.0),
                    palette.text_muted,
                    clip,
                );
            }
        }
    }

    // Pass 1: Draw all edges and arrowheads before edge labels so crossing edges never
    // strike through another edge's label pill.
    let edge_color = palette.text_muted;
    let mut edge_labels: Vec<(f32, f32, f32, f32, String)> = Vec::new();
    for edge in &flow.edges {
        if edge.line == Line::Hidden || edge.from >= n || edge.to >= n {
            continue;
        }
        let a = rects[edge.from];
        let b = rects[edge.to];
        let (x0, y0, x1, y1) = connect_rects(a, b, horizontal);
        let width = if edge.line == Line::Thick { 2.2 } else { 1.3 };
        if edge.line == Line::Dotted {
            draw_dashed_line(frame, x0, y0, x1, y1, width, edge_color, clip);
        } else {
            frame.stroke(&[Stroke::Line(x0, y0, x1, y1)], width, edge_color, clip);
        }
        if edge.head != Head::None {
            draw_arrow_head(frame, x0, y0, x1, y1, edge_color, clip);
        }
        if edge.tail != Head::None {
            draw_arrow_head(frame, x1, y1, x0, y0, edge_color, clip);
        }
        if !edge.label.is_empty() {
            edge_labels.push((x0, y0, x1, y1, node_display_label(&edge.label)));
        }
    }

    // Pass 2: Place and draw edge labels with collision avoidance against already-placed
    // labels and node boxes.
    let lbl_font = (font - 1.5).max(9.0);
    let mut placed_labels: Vec<Rect> = Vec::with_capacity(edge_labels.len());
    for (x0, y0, x1, y1, lbl) in edge_labels {
        let tw = frame.measure(FontKind::Ui, lbl_font, &lbl);
        let pill = place_edge_label_pill(
            (x0, y0, x1, y1),
            tw + 8.0,
            lbl_font * 1.3,
            &placed_labels,
            &rects,
        );
        placed_labels.push(pill);
        frame.rect_clipped(pill, palette.editor_bg, 3.0, clip);
        draw_centered_text(frame, &lbl, pill, lbl_font, palette.text_muted, clip);
    }

    // Draw nodes.
    let node_fill = palette.sidebar_bg;
    let node_border = palette.accent.alpha(0.72);
    for (idx, node) in flow.nodes.iter().enumerate() {
        let r = rects[idx];
        match node.shape {
            Shape::Diamond => {
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                let rx = r.w * 0.5;
                let ry = r.h * 0.56;
                frame.rect_clipped(r, node_fill, 4.0, clip);
                frame.stroke(
                    &[
                        Stroke::Line(cx, cy - ry, cx + rx, cy),
                        Stroke::Line(cx + rx, cy, cx, cy + ry),
                        Stroke::Line(cx, cy + ry, cx - rx, cy),
                        Stroke::Line(cx - rx, cy, cx, cy - ry),
                    ],
                    1.3,
                    node_border,
                    clip,
                );
            }
            Shape::Circle | Shape::DoubleCircle => {
                let radius = (r.w.min(r.h) * 0.5).max(10.0);
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                frame.rect_clipped(
                    Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                    node_fill,
                    radius,
                    clip,
                );
                frame.stroke(&[Stroke::Circle(cx, cy, radius)], 1.3, node_border, clip);
                if node.shape == Shape::DoubleCircle {
                    frame.stroke(
                        &[Stroke::Circle(cx, cy, (radius - 3.0).max(4.0))],
                        1.1,
                        node_border,
                        clip,
                    );
                }
            }
            Shape::Stadium => {
                let rad = r.h * 0.5;
                frame.rect_clipped(r, node_fill, rad, clip);
                draw_rect_border(frame, r, 1.3, node_border, clip);
            }
            Shape::Round => {
                frame.rect_clipped(r, node_fill, 8.0, clip);
                draw_rect_border(frame, r, 1.3, node_border, clip);
            }
            Shape::Subroutine => {
                frame.rect_clipped(r, node_fill, 3.0, clip);
                draw_rect_border(frame, r, 1.3, node_border, clip);
                frame.stroke(
                    &[
                        Stroke::Line(r.x + 5.0, r.y, r.x + 5.0, r.bottom()),
                        Stroke::Line(r.right() - 5.0, r.y, r.right() - 5.0, r.bottom()),
                    ],
                    1.1,
                    node_border,
                    clip,
                );
            }
            _ => {
                frame.rect_clipped(r, node_fill, 4.0, clip);
                draw_rect_border(frame, r, 1.3, node_border, clip);
            }
        }
        let label = node_display_label(&node.label);
        draw_centered_text(frame, &label, r, font, palette.text, clip);
    }
}

fn paint_sequence(
    frame: &mut Painter<'_, '_>,
    seq: &Sequence,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let count = seq.actors.len();
    if count == 0 {
        return;
    }
    let col_w = inner.w / count as f32;
    let box_h = (font * 2.0).max(26.0);
    let mut centers = Vec::with_capacity(count);

    for (i, actor) in seq.actors.iter().enumerate() {
        let cx = inner.x + i as f32 * col_w + col_w * 0.5;
        centers.push(cx);
        let tw = frame.measure(FontKind::Ui, font, &actor.label);
        let bw = (tw + 20.0).clamp(48.0, (col_w - 10.0).max(48.0));
        let top_box = Rect::new(cx - bw * 0.5, inner.y, bw, box_h);
        frame.rect_clipped(top_box, palette.sidebar_bg, 5.0, clip);
        draw_rect_border(frame, top_box, 1.2, palette.accent.alpha(0.72), clip);
        draw_centered_text(frame, &actor.label, top_box, font, palette.text, clip);

        draw_dashed_line(
            frame,
            cx,
            top_box.bottom() + 2.0,
            cx,
            inner.bottom(),
            1.1,
            palette.border,
            clip,
        );
    }

    let step_area_top = inner.y + box_h + 14.0;
    let step_count = seq.events.len().max(1);
    let step_h = ((inner.bottom() - step_area_top) / step_count as f32).clamp(20.0, 34.0);
    let msg_font = (font - 1.0).max(9.5);

    for (idx, ev) in seq.events.iter().enumerate() {
        let y = step_area_top + idx as f32 * step_h + step_h * 0.5;
        match ev {
            parser::Event::Message {
                from,
                to,
                text,
                dotted,
                ..
            } => {
                let x0 = centers.get(*from).copied().unwrap_or(inner.x);
                let x1 = centers.get(*to).copied().unwrap_or(inner.right());
                if from == to {
                    let loop_w = (col_w * 0.35).clamp(20.0, 44.0);
                    frame.stroke(
                        &[
                            Stroke::Line(x0, y - 5.0, x0 + loop_w, y - 5.0),
                            Stroke::Line(x0 + loop_w, y - 5.0, x0 + loop_w, y + 6.0),
                            Stroke::Line(x0 + loop_w, y + 6.0, x0, y + 6.0),
                        ],
                        1.2,
                        palette.text_muted,
                        clip,
                    );
                    draw_arrow_head(
                        frame,
                        x0 + loop_w,
                        y + 6.0,
                        x0,
                        y + 6.0,
                        palette.text_muted,
                        clip,
                    );
                } else {
                    if *dotted {
                        draw_dashed_line(frame, x0, y, x1, y, 1.2, palette.text_muted, clip);
                    } else {
                        frame.stroke(&[Stroke::Line(x0, y, x1, y)], 1.3, palette.text_muted, clip);
                    }
                    draw_arrow_head(frame, x0, y, x1, y, palette.text_muted, clip);
                }
                if !text.is_empty() {
                    let mx = (x0 + x1) * 0.5;
                    let tw = frame.measure(FontKind::Ui, msg_font, text);
                    let lbl_rect = Rect::new(mx - tw * 0.5, y - msg_font - 4.0, tw, msg_font + 2.0);
                    draw_centered_text(frame, text, lbl_rect, msg_font, palette.text, clip);
                }
            }
            parser::Event::Note { actors, text, .. } => {
                let x0 = centers.get(actors.0).copied().unwrap_or(inner.x);
                let x1 = centers.get(actors.1).copied().unwrap_or(x0);
                let cx = (x0 + x1) * 0.5;
                let tw = frame.measure(FontKind::Ui, msg_font, text);
                let nr = Rect::new(cx - tw * 0.5 - 8.0, y - 10.0, tw + 16.0, 20.0);
                frame.rect_clipped(nr, palette.accent.alpha(0.14), 4.0, clip);
                draw_rect_border(frame, nr, 1.0, palette.accent.alpha(0.55), clip);
                draw_centered_text(frame, text, nr, msg_font, palette.text, clip);
            }
            _ => {}
        }
    }
}

fn paint_pie(
    frame: &mut Painter<'_, '_>,
    pie: &Pie,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let mut y = inner.y;
    if let Some(title) = &pie.title {
        draw_text_left(frame, title, inner.x, y, font + 1.0, palette.text, clip);
        y += 24.0;
    }
    let total: f64 = pie.slices.iter().map(|(_, v)| *v).sum();
    if total <= 0.0 {
        return;
    }
    let colors = accent_series(palette);
    let bar_h = 16.0;
    let mut bx = inner.x;
    for (idx, (_, value)) in pie.slices.iter().enumerate() {
        let ratio = (*value / total) as f32;
        let seg_w = (inner.w * ratio).max(2.0);
        frame.rect_clipped(
            Rect::new(bx, y, seg_w, bar_h),
            colors[idx % colors.len()],
            2.0,
            clip,
        );
        bx += seg_w;
    }
    y += bar_h + 10.0;

    for (idx, (label, value)) in pie.slices.iter().enumerate() {
        if y + 20.0 > inner.bottom() {
            break;
        }
        let color = colors[idx % colors.len()];
        let pct = (*value / total) * 100.0;
        frame.rect_clipped(Rect::new(inner.x, y + 4.0, 10.0, 10.0), color, 3.0, clip);
        let text = if pie.show_data {
            format!("{label}: {value:.1} ({pct:.1}%)")
        } else {
            format!("{label}  {pct:.1}%")
        };
        draw_text_left(frame, &text, inner.x + 16.0, y, font, palette.text, clip);
        y += 22.0;
    }
}

fn paint_class(
    frame: &mut Painter<'_, '_>,
    class: &Class,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let n = class.classes.len();
    if n == 0 {
        return;
    }
    let cols = (inner.w / 170.0).floor().max(1.0) as usize;
    let rows = n.div_ceil(cols);
    let cell_w = inner.w / cols as f32;
    let cell_h = inner.h / rows as f32;
    let mut rects = Vec::with_capacity(n);

    for (idx, c) in class.classes.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let card = Rect::new(
            inner.x + col as f32 * cell_w + 6.0,
            inner.y + row as f32 * cell_h + 6.0,
            (cell_w - 14.0).max(80.0),
            (cell_h - 14.0).max(40.0),
        );
        rects.push(card);
        frame.rect_clipped(card, palette.sidebar_bg, 5.0, clip);
        draw_rect_border(frame, card, 1.2, palette.accent.alpha(0.72), clip);

        let header_h = (font * 1.8).max(22.0);
        let header = Rect::new(card.x, card.y, card.w, header_h);
        frame.rect_clipped(header, palette.accent.alpha(0.12), 5.0, clip);
        draw_centered_text(frame, &c.label, header, font, palette.text, clip);
        frame.stroke(
            &[Stroke::Line(
                card.x,
                header.bottom(),
                card.right(),
                header.bottom(),
            )],
            1.0,
            palette.border,
            clip,
        );

        let item_font = (font - 1.5).max(9.0);
        let mut iy = header.bottom() + 4.0;
        for m in c.attributes.iter().chain(c.methods.iter()) {
            if iy + item_font + 2.0 > card.bottom() {
                break;
            }
            draw_text_left(
                frame,
                m,
                card.x + 8.0,
                iy,
                item_font,
                palette.text_muted,
                clip,
            );
            iy += item_font * 1.35;
        }
    }

    for rel in &class.relations {
        if let (Some(&a), Some(&b)) = (rects.get(rel.from), rects.get(rel.to)) {
            let (x0, y0, x1, y1) = connect_rects(a, b, true);
            if rel.dotted {
                draw_dashed_line(frame, x0, y0, x1, y1, 1.2, palette.text_muted, clip);
            } else {
                frame.stroke(
                    &[Stroke::Line(x0, y0, x1, y1)],
                    1.2,
                    palette.text_muted,
                    clip,
                );
            }
            draw_arrow_head(frame, x0, y0, x1, y1, palette.text_muted, clip);
        }
    }
}

fn paint_er(
    frame: &mut Painter<'_, '_>,
    er: &Er,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let n = er.entities.len();
    if n == 0 {
        return;
    }
    let cols = (inner.w / 180.0).floor().max(1.0) as usize;
    let rows = n.div_ceil(cols);
    let cell_w = inner.w / cols as f32;
    let cell_h = inner.h / rows as f32;
    let mut rects = Vec::with_capacity(n);

    for (idx, ent) in er.entities.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let card = Rect::new(
            inner.x + col as f32 * cell_w + 6.0,
            inner.y + row as f32 * cell_h + 6.0,
            (cell_w - 14.0).max(80.0),
            (cell_h - 14.0).max(38.0),
        );
        rects.push(card);
        frame.rect_clipped(card, palette.sidebar_bg, 5.0, clip);
        draw_rect_border(frame, card, 1.2, palette.syntax[2].alpha(0.72), clip);

        let header_h = (font * 1.75).max(22.0);
        let header = Rect::new(card.x, card.y, card.w, header_h);
        frame.rect_clipped(header, palette.syntax[2].alpha(0.12), 5.0, clip);
        draw_centered_text(frame, &ent.label, header, font, palette.text, clip);

        let item_font = (font - 1.5).max(9.0);
        let mut iy = header.bottom() + 4.0;
        for attr in &ent.attributes {
            if iy + item_font + 2.0 > card.bottom() {
                break;
            }
            let line = if attr.keys.is_empty() {
                format!("{} {}", attr.kind, attr.name)
            } else {
                format!("{} {} ({})", attr.kind, attr.name, attr.keys)
            };
            draw_text_left(
                frame,
                &line,
                card.x + 8.0,
                iy,
                item_font,
                palette.text_muted,
                clip,
            );
            iy += item_font * 1.35;
        }
    }

    for link in &er.links {
        if let (Some(&a), Some(&b)) = (rects.get(link.from), rects.get(link.to)) {
            let (x0, y0, x1, y1) = connect_rects(a, b, true);
            if !link.identifying {
                draw_dashed_line(frame, x0, y0, x1, y1, 1.2, palette.text_muted, clip);
            } else {
                frame.stroke(
                    &[Stroke::Line(x0, y0, x1, y1)],
                    1.2,
                    palette.text_muted,
                    clip,
                );
            }
        }
    }
}

fn mind_children(map: &Mindmap, parent_idx: usize) -> Vec<usize> {
    map.nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| (n.parent == Some(parent_idx)).then_some(i))
        .collect()
}

fn count_mind_leaves(map: &Mindmap, idx: usize) -> usize {
    if idx >= map.nodes.len() {
        return 0;
    }
    let kids = mind_children(map, idx);
    if kids.is_empty() {
        1
    } else {
        kids.into_iter().map(|k| count_mind_leaves(map, k)).sum()
    }
}

fn max_mind_depth(map: &Mindmap, idx: usize) -> usize {
    if idx >= map.nodes.len() {
        return 0;
    }
    let kids = mind_children(map, idx);
    if kids.is_empty() {
        1
    } else {
        1 + kids
            .into_iter()
            .map(|k| max_mind_depth(map, k))
            .max()
            .unwrap_or(0)
    }
}

fn paint_mindmap(
    frame: &mut Painter<'_, '_>,
    map: &Mindmap,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    if map.nodes.is_empty() {
        return;
    }
    let depth = max_mind_depth(map, 0).max(1);
    let col_w = (inner.w / depth as f32).max(64.0);
    let colors = accent_series(palette);
    paint_mind_node(
        frame, map, 0, 0, inner.y, inner.h, inner.x, col_w, font, &colors, palette, clip,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_mind_node(
    frame: &mut Painter<'_, '_>,
    map: &Mindmap,
    idx: usize,
    level: usize,
    y0: f32,
    span_h: f32,
    base_x: f32,
    col_w: f32,
    font: f32,
    colors: &[Color; 6],
    palette: &Palette,
    clip: Rect,
) -> (f32, f32) {
    let node = &map.nodes[idx];
    let cy = y0 + span_h * 0.5;
    let label = node_display_label(&node.label);
    let tw = frame.measure(FontKind::Ui, font, &label);
    let bw = (tw + 18.0).clamp(40.0, (col_w - 14.0).max(40.0));
    let bh = (font * 1.8).clamp(22.0, 28.0);
    let bx = base_x + level as f32 * col_w;
    let r = Rect::new(bx, cy - bh * 0.5, bw, bh);

    let accent = colors[level % colors.len()];
    let kids = mind_children(map, idx);
    let total_leaves = count_mind_leaves(map, idx).max(1) as f32;
    let mut cur_y = y0;
    for child in kids {
        let child_h = span_h * (count_mind_leaves(map, child).max(1) as f32 / total_leaves);
        let (cx, ccy) = paint_mind_node(
            frame,
            map,
            child,
            level + 1,
            cur_y,
            child_h,
            base_x,
            col_w,
            font,
            colors,
            palette,
            clip,
        );
        frame.stroke(
            &[Stroke::Line(r.right(), cy, cx, ccy)],
            1.2,
            accent.alpha(0.72),
            clip,
        );
        cur_y += child_h;
    }

    frame.rect_clipped(r, palette.sidebar_bg, bh * 0.45, clip);
    draw_rect_border(frame, r, 1.3, accent, clip);
    draw_centered_text(frame, &label, r, font, palette.text, clip);
    (r.x, cy)
}

fn paint_git(
    frame: &mut Painter<'_, '_>,
    git: &Git,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let branches = git.branches.len().max(1);
    let commits = git.commits.len().max(1);
    let label_w = 88.0_f32.min(inner.w * 0.28);
    let track_x = inner.x + label_w;
    let track_w = (inner.w - label_w - 12.0).max(40.0);
    let row_h = (inner.h / branches as f32).clamp(24.0, 38.0);
    let step_x = (track_w / commits as f32).clamp(22.0, 64.0);
    let colors = accent_series(palette);

    for (b_idx, name) in git.branches.iter().enumerate() {
        let y = inner.y + b_idx as f32 * row_h + row_h * 0.5;
        let color = colors[b_idx % colors.len()];
        draw_text_left(frame, name, inner.x, y - font * 0.55, font, color, clip);
        frame.stroke(
            &[Stroke::Line(track_x, y, track_x + track_w, y)],
            1.4,
            color.alpha(0.45),
            clip,
        );
    }

    let mut positions = Vec::with_capacity(git.commits.len());
    for (c_idx, c) in git.commits.iter().enumerate() {
        let x = track_x + 12.0 + c_idx as f32 * step_x;
        let y = inner.y + c.branch as f32 * row_h + row_h * 0.5;
        positions.push((x, y));
    }

    for (c_idx, c) in git.commits.iter().enumerate() {
        let (x, y) = positions[c_idx];
        let color = colors[c.branch % colors.len()];
        for &p in &c.parents {
            if let Some(&(px, py)) = positions.get(p) {
                frame.stroke(&[Stroke::Line(px, py, x, y)], 1.5, color, clip);
            }
        }
        frame.rect_clipped(Rect::new(x - 5.0, y - 5.0, 10.0, 10.0), color, 5.0, clip);
        if let Some(tag) = &c.tag {
            let tag_font = (font - 2.0).max(8.5);
            draw_text_left(
                frame,
                tag,
                x - 8.0,
                y - 16.0,
                tag_font,
                palette.text_muted,
                clip,
            );
        }
    }
}

fn paint_gantt(
    frame: &mut Painter<'_, '_>,
    gantt: &Gantt,
    inner: Rect,
    font: f32,
    palette: &Palette,
    clip: Rect,
) {
    let mut y = inner.y;
    if let Some(title) = &gantt.title {
        draw_text_left(frame, title, inner.x, y, font + 1.0, palette.text, clip);
        y += 24.0;
    }
    if gantt.tasks.is_empty() {
        return;
    }
    let min_t = gantt.tasks.iter().map(|t| t.start).min().unwrap_or(0);
    let max_t = gantt
        .tasks
        .iter()
        .map(|t| t.end)
        .max()
        .unwrap_or_else(|| min_t.saturating_add(1))
        .max(min_t.saturating_add(1));
    let span = (max_t.saturating_sub(min_t).max(1)) as f64;
    let label_w = (inner.w * 0.32).clamp(80.0, 160.0);
    let bar_x = inner.x + label_w + 8.0;
    let bar_w = (inner.w - label_w - 12.0).max(40.0);
    let colors = accent_series(palette);
    let row_h = ((inner.bottom() - y) / gantt.tasks.len() as f32).clamp(20.0, 28.0);

    for (idx, task) in gantt.tasks.iter().enumerate() {
        if y + row_h > inner.bottom() + 2.0 {
            break;
        }
        draw_text_left(
            frame,
            &task.name,
            inner.x,
            y + 3.0,
            font - 0.5,
            palette.text,
            clip,
        );
        let sx = bar_x + ((task.start - min_t) as f64 / span) as f32 * bar_w;
        let ex = bar_x + ((task.end - min_t) as f64 / span) as f32 * bar_w;
        let w = (ex - sx).max(8.0);
        let color = if task.crit {
            palette.error
        } else if task.done {
            palette.text_muted.alpha(0.58)
        } else {
            colors[idx % colors.len()]
        };
        frame.rect_clipped(
            Rect::new(sx, y + 3.0, w, (row_h - 8.0).max(10.0)),
            color,
            4.0,
            clip,
        );
        y += row_h;
    }
}

fn node_display_label(raw: &str) -> String {
    let first = raw.lines().next().unwrap_or(raw).trim();
    if first.chars().count() > 28 {
        let mut s: String = first.chars().take(27).collect();
        s.push('…');
        s
    } else {
        first.to_owned()
    }
}

fn connect_rects(a: Rect, b: Rect, horizontal: bool) -> (f32, f32, f32, f32) {
    let acx = a.x + a.w * 0.5;
    let acy = a.y + a.h * 0.5;
    let bcx = b.x + b.w * 0.5;
    let bcy = b.y + b.h * 0.5;
    if horizontal {
        if bcx >= acx {
            (a.right(), acy, b.x, bcy)
        } else {
            (a.x, acy, b.right(), bcy)
        }
    } else if bcy >= acy {
        (acx, a.bottom(), bcx, b.y)
    } else {
        (acx, a.y, bcx, b.bottom())
    }
}

fn draw_rect_border(frame: &mut Painter<'_, '_>, rect: Rect, width: f32, color: Color, clip: Rect) {
    frame.stroke(
        &[
            Stroke::Line(rect.x, rect.y, rect.right(), rect.y),
            Stroke::Line(rect.right(), rect.y, rect.right(), rect.bottom()),
            Stroke::Line(rect.right(), rect.bottom(), rect.x, rect.bottom()),
            Stroke::Line(rect.x, rect.bottom(), rect.x, rect.y),
        ],
        width,
        color,
        clip,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_dashed_line(
    frame: &mut Painter<'_, '_>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    color: Color,
    clip: Rect,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return;
    }
    let dash = 5.0;
    let gap = 4.0;
    let step = dash + gap;
    let ux = dx / dist;
    let uy = dy / dist;
    let mut d = 0.0;
    let mut segs = Vec::new();
    while d < dist {
        let end = (d + dash).min(dist);
        segs.push(Stroke::Line(
            x0 + ux * d,
            y0 + uy * d,
            x0 + ux * end,
            y0 + uy * end,
        ));
        d += step;
    }
    frame.stroke(&segs, width, color, clip);
}

fn draw_arrow_head(
    frame: &mut Painter<'_, '_>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: Color,
    clip: Rect,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return;
    }
    let ux = dx / dist;
    let uy = dy / dist;
    let size = 6.5;
    let spread = 3.5;
    let bx = x1 - ux * size;
    let by = y1 - uy * size;
    let px = -uy * spread;
    let py = ux * spread;
    frame.stroke(
        &[
            Stroke::Line(x1, y1, bx + px, by + py),
            Stroke::Line(x1, y1, bx - px, by - py),
        ],
        1.4,
        color,
        clip,
    );
}

fn draw_centered_text(
    frame: &mut Painter<'_, '_>,
    text: &str,
    rect: Rect,
    size: f32,
    color: Color,
    clip: Rect,
) {
    let tw = frame.measure(FontKind::Ui, size, text);
    let m = frame.metrics(FontKind::Ui, size);
    let text_h = m.ascent + m.descent;
    let tx = rect.x + ((rect.w - tw) * 0.5).max(2.0);
    let baseline = rect.y + (rect.h - text_h) * 0.5 + m.ascent;
    frame.text(FontKind::Ui, size, tx, baseline, text, color, clip);
}

fn draw_text_left(
    frame: &mut Painter<'_, '_>,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    color: Color,
    clip: Rect,
) {
    let m = frame.metrics(FontKind::Ui, size);
    frame.text(FontKind::Ui, size, x, y + m.ascent, text, color, clip);
}

fn rects_overlap_padded(a: Rect, b: Rect, pad: f32) -> bool {
    a.x - pad < b.right()
        && a.right() + pad > b.x
        && a.y - pad < b.bottom()
        && a.bottom() + pad > b.y
}

/// Choose a pill rectangle along edge `(x0, y0) -> (x1, y1)` that avoids colliding with
/// already-placed edge labels and node boxes whenever possible.
fn place_edge_label_pill(
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    w: f32,
    h: f32,
    placed_labels: &[Rect],
    node_rects: &[Rect],
) -> Rect {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    // Unit normal perpendicular to the edge for lateral nudging when midpoints coincide.
    let nx = -dy / len;
    let ny = dx / len;
    let nudge = h + 4.0;

    let candidates: [(f32, f32); 11] = [
        (0.50, 0.0),
        (0.36, 0.0),
        (0.64, 0.0),
        (0.50, nudge),
        (0.50, -nudge),
        (0.28, 0.0),
        (0.72, 0.0),
        (0.36, nudge),
        (0.36, -nudge),
        (0.64, nudge),
        (0.64, -nudge),
    ];

    let mut best = Rect::new((x0 + x1) * 0.5 - w * 0.5, (y0 + y1) * 0.5 - h * 0.5, w, h);
    let mut best_score = usize::MAX;

    for (t, perp) in candidates {
        let cx = x0 + dx * t + nx * perp;
        let cy = y0 + dy * t + ny * perp;
        let candidate = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);
        let label_hits = placed_labels
            .iter()
            .filter(|&&r| rects_overlap_padded(candidate, r, 3.0))
            .count();
        let node_hits = node_rects
            .iter()
            .filter(|&&r| rects_overlap_padded(candidate, r, 2.0))
            .count();
        let score = label_hits * 10 + node_hits;
        if score < best_score {
            best_score = score;
            best = candidate;
            if score == 0 {
                break;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_label_placement_avoids_overlapping_existing_labels() {
        let first = place_edge_label_pill((0.0, 0.0, 200.0, 0.0), 40.0, 16.0, &[], &[]);
        let second = place_edge_label_pill((0.0, 0.0, 200.0, 0.0), 40.0, 16.0, &[first], &[]);
        assert!(
            !rects_overlap_padded(first, second, 2.0),
            "second edge label should shift away from first: {first:?} vs {second:?}"
        );
    }

    #[test]
    fn prepares_all_supported_mermaid_diagram_families() {
        let samples = [
            "flowchart TD\n  A[Start] --> B{Check}\n  B -->|Yes| C[Done]",
            "sequenceDiagram\n  Alice->>Bob: Hello\n  Bob-->>Alice: Hi",
            "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85",
            "classDiagram\n  Animal <|-- Duck\n  Animal : +int age",
            "erDiagram\n  USER ||--o{ ORDER : places",
            "mindmap\n  root((Wisp))\n    Notes\n    Tools",
            "gitGraph\n  commit\n  branch dev\n  commit",
            "gantt\n  title Plan\n  Task A :a1, 2026-01-01, 5d",
        ];
        for src in samples {
            let prep = prepare_mermaid(src, 600.0, 14.0).expect("valid mermaid should prepare");
            assert!(prep.height >= MIN_DIAGRAM_HEIGHT);
        }
        assert!(prepare_mermaid("not a mermaid diagram", 600.0, 14.0).is_none());
    }
}
