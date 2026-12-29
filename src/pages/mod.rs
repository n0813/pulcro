//! Page registry: maps the current `Page` to its view.

pub mod clean;
pub mod dashboard;
pub mod defrag;
pub mod drivers;
pub mod performance;
pub mod recovery;
pub mod registry;
pub mod settings;
pub mod software;
pub mod speccy;
pub mod splash;

use gpui::{AnyElement, Context, Styled, div, px};

use crate::app::PulcroApp;
use crate::model::Page;

/// Standard vertical container for a page's content.
pub fn page_col() -> gpui::Div {
    div().flex().flex_col().gap(px(18.)).w_full().pb(px(6.))
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    match app.page {
        Page::Dashboard => dashboard::render(app, cx),
        Page::Clean => clean::render(app, cx),
        Page::Registry => registry::render(app, cx),
        Page::Performance => performance::render(app, cx),
        Page::Drivers => drivers::render(app, cx),
        Page::Software => software::render(app, cx),
        Page::Defrag => defrag::render(app, cx),
        Page::Recovery => recovery::render(app, cx),
        Page::Speccy => speccy::render(app, cx),
        Page::Settings => settings::render(app, cx),
    }
}
