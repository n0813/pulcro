//! Vector brand logo widget (embedded `assets/logo.svg`).

use gpui::prelude::*;
use gpui::{IntoElement, px, rgb, svg};

/// Renders the Pulcro logo at the requested square size.
pub fn logo(size: f32) -> impl IntoElement {
    svg()
        .data(include_bytes!("../assets/logo.svg"))
        .size(px(size))
        .flex_none()
        .text_color(rgb(0xFFFFFF))
}
