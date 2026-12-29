//! Small reusable UI building blocks shared by all pages.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Background, ClickEvent, FontWeight, IntoElement, Path, PathBuilder, Rgba,
    SharedString, StatefulInteractiveElement, Window, canvas, div, point, px, relative, rgb,
};

use crate::theme as t;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

/// White rounded card with a subtle border and shadow.
pub fn card() -> gpui::Div {
    div()
        .bg(c(t::CARD))
        .rounded_xl()
        .border_1()
        .border_color(c(t::BORDER))
        .shadow_sm()
}

pub fn hline() -> gpui::Div {
    div().w_full().h(px(1.)).bg(c(t::BORDER))
}

pub fn dot(color: u32, size: f32) -> gpui::Div {
    div().flex_none().size(px(size)).rounded_full().bg(c(color))
}

pub fn icon_chip(icon: impl Into<SharedString>, fg: u32, bg: u32, size: f32) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_lg()
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(size * 0.46))
        .child(icon.into())
}

pub fn tag(text: impl Into<SharedString>, fg: u32, bg: u32) -> gpui::Div {
    div()
        .flex_none()
        .px_2()
        .py(px(2.))
        .rounded_md()
        .bg(c(bg))
        .text_color(c(fg))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(text.into())
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Ghost,
}

fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: BtnKind,
    small: bool,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (pad_x, pad_y, text_size) = if small {
        (px(12.), px(6.), px(12.))
    } else {
        (px(16.), px(9.), px(13.))
    };
    let base = div()
        .id(id.into())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .px(pad_x)
        .py(pad_y)
        .text_size(text_size)
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap();

    let base = if small {
        base.rounded_md()
    } else {
        base.rounded_lg()
    };

    let styled = match (kind, enabled) {
        (BtnKind::Primary, true) => base
            .bg(c(t::ACCENT))
            .text_color(c(0xFFFFFF))
            .cursor_pointer()
            .hover(|s| s.bg(c(t::ACCENT_HOVER)))
            .on_click(handler),
        (BtnKind::Secondary, true) => base
            .bg(c(t::CARD))
            .border_1()
            .border_color(c(t::BORDER_STRONG))
            .text_color(c(t::TEXT))
            .cursor_pointer()
            .hover(|s| s.bg(c(t::SUBTLE)).border_color(c(t::TEXT_FAINT)))
            .on_click(handler),
        (BtnKind::Ghost, true) => base
            .text_color(c(t::TEXT_MUTED))
            .cursor_pointer()
            .hover(|s| s.bg(c(0xECEFF3)).text_color(c(t::TEXT)))
            .on_click(handler),
        (_, false) => base.bg(c(0xE9ECF1)).text_color(c(t::TEXT_FAINT)),
    };

    styled.child(label.into()).into_any_element()
}

pub fn btn_primary(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    button(id, label, BtnKind::Primary, false, enabled, handler)
}

pub fn btn_secondary(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    button(id, label, BtnKind::Secondary, false, enabled, handler)
}

pub fn btn_ghost(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    button(id, label, BtnKind::Ghost, false, enabled, handler)
}

pub fn btn_small_secondary(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    button(id, label, BtnKind::Secondary, true, enabled, handler)
}

pub fn btn_small_ghost(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    button(id, label, BtnKind::Ghost, true, enabled, handler)
}

// ---------------------------------------------------------------------------
// Form controls
// ---------------------------------------------------------------------------

/// Visual checkbox (attach the click handler to a wrapping element or row).
pub fn checkbox(checked: bool, accent: u32) -> gpui::Div {
    let base = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.))
        .rounded_md()
        .border_1();
    if checked {
        base.bg(c(accent))
            .border_color(c(accent))
            .text_color(c(0xFFFFFF))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .child("✓")
    } else {
        base.bg(c(0xFFFFFF))
            .border_color(c(t::BORDER_STRONG))
            .child("")
    }
}

/// Visual toggle switch.
pub fn toggle(on: bool, accent: u32) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .w(px(38.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full()
        .when(on, |s| s.bg(c(accent)).justify_end())
        .when(!on, |s| s.bg(c(0xC7CEDA)).justify_start())
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .bg(c(0xFFFFFF))
                .shadow_sm(),
        )
}

/// Horizontal progress bar. `fraction` is clamped to 0..=1.
pub fn progress_bar(fraction: f32, color: u32) -> gpui::Div {
    progress_bar_h(fraction, color, 8.0)
}

pub fn progress_bar_h(fraction: f32, color: u32, height: f32) -> gpui::Div {
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(c(0xE7EBF0))
        .overflow_hidden()
        .child(div().h_full().w(relative(f)).rounded_full().bg(c(color)))
}

// ---------------------------------------------------------------------------
// Health ring gauge (painted with the low level canvas API)
// ---------------------------------------------------------------------------

fn arc_path(
    center: gpui::Point<gpui::Pixels>,
    radius: f32,
    stroke: f32,
    start: f32,
    end: f32,
) -> Path {
    let sweep = (end - start).abs();
    let segments = ((sweep / std::f32::consts::TAU) * 120.0).ceil().max(2.0) as usize;
    let mut builder = PathBuilder::stroke(px(stroke));
    for i in 0..=segments {
        let angle = start + (end - start) * (i as f32 / segments as f32);
        let p = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    builder
        .build()
        .unwrap_or_else(|_| PathBuilder::stroke(px(stroke)).build().unwrap())
}

/// Circular score gauge with the numeric value in the middle.
pub fn ring_gauge(score: u8, size_px: f32, color: u32, track: u32) -> impl IntoElement {
    let fraction = (score.min(100) as f32 / 100.0).clamp(0.0, 1.0);
    let ring: Background = c(color).into();
    let back: Background = c(track).into();
    let stroke = (size_px * 0.075).max(6.0);

    let painted = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width.as_f32() / 2.0 - stroke / 2.0 - 1.0;
            if radius <= 1.0 {
                return;
            }
            let start = -std::f32::consts::FRAC_PI_2;
            let full = arc_path(center, radius, stroke, start, start + std::f32::consts::TAU);
            window.paint_path(full, back);
            if fraction > 0.001 {
                let partial = arc_path(
                    center,
                    radius,
                    stroke,
                    start,
                    start + fraction * std::f32::consts::TAU,
                );
                window.paint_path(partial, ring);
            }
        },
    )
    .size_full();

    div()
        .relative()
        .flex_none()
        .size(px(size_px))
        .child(painted)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(size_px * 0.27))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(t::TEXT))
                        .child(score.to_string()),
                )
                .child(
                    div()
                        .text_size(px((size_px * 0.085).max(10.0)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(t::TEXT_FAINT))
                        .child("de 100"),
                ),
        )
}

// ---------------------------------------------------------------------------
// Misc helpers
// ---------------------------------------------------------------------------

/// Small empty state box used when a list has nothing to show.
pub fn empty_state(
    icon: &'static str,
    title: &'static str,
    hint: &'static str,
    ok: bool,
) -> impl IntoElement {
    let (fg, bg) = if ok {
        (t::GREEN, t::GREEN_SOFT)
    } else {
        (t::TEXT_MUTED, 0xEEF1F4)
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .py_12()
        .child(icon_chip(icon, fg, bg, 44.0))
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t::TEXT))
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(c(t::TEXT_MUTED))
                .text_center()
                .max_w(px(440.))
                .child(hint),
        )
}

/// Converts a fraction (0..=1) into a stable `relative()` width helper input.
#[allow(dead_code)]
pub fn frac(f: f32) -> f32 {
    if f.is_finite() {
        f.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
