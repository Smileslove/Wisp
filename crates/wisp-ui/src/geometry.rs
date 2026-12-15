// SPDX-License-Identifier: GPL-3.0-or-later

//! UI-owned logical-pixel geometry.

use crate::UiAction;

/// Logical rectangle with a top-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge in logical pixels.
    pub x: f32,
    /// Top edge in logical pixels.
    pub y: f32,
    /// Non-negative logical width.
    pub w: f32,
    /// Non-negative logical height.
    pub h: f32,
}

impl Rect {
    /// Construct a logical rectangle.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Right edge in logical pixels.
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    /// Bottom edge in logical pixels.
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// Left/top inclusive and right/bottom exclusive containment.
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// Intersect two rectangles, returning an empty extent when disjoint.
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// Inset each horizontal and vertical edge, clamping the extent at zero.
    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.x + dx,
            self.y + dy,
            (self.w - dx * 2.0).max(0.0),
            (self.h - dy * 2.0).max(0.0),
        )
    }
}

/// A painted pointer target in logical coordinates.
pub type HitRegion = (Rect, UiAction);
