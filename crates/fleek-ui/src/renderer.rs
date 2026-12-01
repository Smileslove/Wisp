// SPDX-License-Identifier: Apache-2.0

//! Internal shell renderer facade retained for interaction state.

pub(crate) use crate::cache::RenderCaches;
pub(crate) use crate::components::{
    active_caret_content_rect, document_content_height, draw_shell, DrawOutput,
};
