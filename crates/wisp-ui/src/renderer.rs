// SPDX-License-Identifier: GPL-3.0-or-later

//! Internal shell renderer facade retained for interaction state.

pub(crate) use crate::cache::RenderCaches;
pub(crate) use crate::components::{
    active_caret_content_rect, document_content_height, draw_shell, DrawOutput,
};
