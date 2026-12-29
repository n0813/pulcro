//! Branded startup splash screen for Pulcro (shown briefly before the main UI).

use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, IntoElement, div, px, rgb};

use crate::brand;
use crate::logo::logo;
use crate::theme as t;
use crate::widgets as w;

pub fn render(frame: u8) -> AnyElement {
    let active_dot = (frame as usize) % 4;
    let mut dots = div().flex().items_center().gap_2();
    for index in 0..4 {
        let color = if index == active_dot {
            t::ACCENT
        } else {
            t::SIDEBAR_HOVER
        };
        dots = dots.child(w::dot(color, 9.0));
    }

    div()
        .id("splash-root")
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_5()
        .bg(rgb(t::SIDEBAR))
        .text_color(rgb(0xFFFFFF))
        .child(logo(112.0))
        .child(
            div()
                .text_size(px(42.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
                .child(brand::APP_NAME),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(rgb(t::SIDEBAR_TEXT))
                .child(brand::APP_TAGLINE),
        )
        .child(div().mt_2().child(dots))
        .child(
            div()
                .absolute()
                .bottom(px(26.))
                .text_size(px(11.))
                .text_color(rgb(t::SIDEBAR_FAINT))
                .child(format!(
                    "v{} · {} · Sin cuentas ni claves",
                    brand::APP_VERSION,
                    brand::APP_LICENSE_LABEL
                )),
        )
        .into_any_element()
}
