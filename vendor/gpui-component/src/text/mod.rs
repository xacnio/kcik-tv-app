mod format;
mod inline;
mod node;
mod style;
mod text_view;
mod utils;

use gpui::App;
pub use style::*;
pub use text_view::*;

/// What opens a link clicked in a text view (the app's own, e.g. asking first); unset, the browser.
static LINK_OPENER: std::sync::OnceLock<fn(&str, &mut App)> = std::sync::OnceLock::new();

/// Sets what opens the links clicked in text views (once).
pub fn set_link_opener(open: fn(&str, &mut App)) {
    let _ = LINK_OPENER.set(open);
}

pub(crate) fn open_link(url: &str, cx: &mut App) {
    match LINK_OPENER.get() {
        Some(open) => open(url, cx),
        None => cx.open_url(url),
    }
}

pub(crate) fn init(cx: &mut App) {
    text_view::init(cx);
}
