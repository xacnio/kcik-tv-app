//! Window-wide keyboard shortcuts ([`Global`], handled by the root before anything else sees the key) and the
//! help dialog listing them along with the player's, the stream feed's and the chat's.

use crate::system::i18n::t;
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, FontWeight, IntoElement, KeystrokeEvent, SharedString, div, prelude::*, px,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Global {
    /// Ctrl+K, or / while not typing.
    Search,
    /// Alt+Left.
    Back,
    /// Ctrl+,
    Settings,
    /// Ctrl+L: "Lock now" (nothing while the app lock is off).
    Lock,
    /// F1, or ? while not typing.
    Help,
    /// Escape, only while the help is open.
    Close,
}

/// The window-wide shortcut `event` is, if any.
pub fn global(event: &KeystrokeEvent, help_open: bool) -> Option<Global> {
    let k = &event.keystroke;
    let m = &k.modifiers;
    // In a text field / and ? are text.
    let typing = event.context_stack.iter().any(|c| c.contains("Input"));
    let key = k.key.as_str();
    let ch = k.key_char.as_deref();
    let plain = !m.control && !m.alt && !m.platform && !m.function;
    let question = key == "?" || ch == Some("?") || (key == "/" && m.shift);
    let slash = (key == "/" && !m.shift) || (ch == Some("/") && key != "?");
    Some(match key {
        "escape" if help_open && !m.modified() => Global::Close,
        "f1" if !m.modified() => Global::Help,
        _ if plain && question && !typing => Global::Help,
        "k" if m.control && !m.alt && !m.shift => Global::Search,
        _ if plain && slash && !typing => Global::Search,
        "left" if m.alt && !m.control && !m.shift => Global::Back,
        "," if m.control && !m.alt && !m.shift => Global::Settings,
        "l" if m.control
            && !m.alt
            && !m.shift
            && crate::account::vault::method() != crate::account::vault::Method::Off =>
        {
            Global::Lock
        }
        _ => return None,
    })
}

/// One line: the keys (alternatives, each a chord) and what they do.
struct Row {
    keys: Vec<Vec<SharedString>>,
    what: SharedString,
}

fn row(keys: &[&[&str]], what: SharedString) -> Row {
    Row {
        keys: keys
            .iter()
            .map(|chord| chord.iter().map(|k| key_name(k)).collect())
            .collect(),
        what,
    }
}

/// A key cap's text, translated where keyboards differ (Ctrl is Strg on German ones).
fn key_name(key: &str) -> SharedString {
    match key {
        "ctrl" => t("key_ctrl"),
        "space" => t("key_space"),
        "enter" => t("key_enter"),
        "home" => t("key_home"),
        "pgup" => t("key_page_up"),
        "pgdn" => t("key_page_down"),
        other => SharedString::from(other.to_string()),
    }
}

fn sections() -> Vec<(&'static str, SharedString, Vec<Row>)> {
    vec![
        (
            "keyboard",
            t("shortcuts_general"),
            vec![
                row(&[&["ctrl", "K"], &["/"]], t("shortcut_search")),
                row(&[&["Alt", "←"]], t("shortcut_back")),
                row(&[&["ctrl", ","]], t("settings")),
                row(&[&["ctrl", "L"]], t("shortcut_lock")),
                row(&[&["F1"], &["?"]], t("shortcuts_title")),
            ],
        ),
        (
            "play",
            t("shortcuts_player"),
            vec![
                row(&[&["space"], &["K"]], t("shortcut_play_pause")),
                row(&[&["M"]], t("shortcut_mute")),
                row(&[&["↑"], &["↓"]], t("shortcut_volume")),
                row(&[&["←"], &["→"], &["J"], &["L"]], t("shortcut_seek")),
                row(&[&["F"]], t("shortcut_fullscreen")),
                row(&[&["Esc"]], t("shortcut_leave_fullscreen")),
                row(&[&["S"]], t("shortcut_screenshot")),
                row(&[&["Z"]], t("shortcut_fit_fill")),
                row(&[&["C"]], t("player_create_clip")),
                row(&[&["home"]], t("shortcut_start")),
            ],
        ),
        (
            "radio",
            t("shortcuts_live"),
            vec![
                row(&[&["T"]], t("shortcut_theater")),
                row(&[&["ctrl", "↑"], &["pgup"]], t("shortcut_prev_channel")),
                row(&[&["ctrl", "↓"], &["pgdn"]], t("shortcut_next_channel")),
            ],
        ),
        (
            "gallery-vertical-end",
            t("shortcuts_feed"),
            vec![
                row(&[&["↑"], &["↓"], &["J"], &["K"]], t("shortcut_feed_move")),
                row(&[&["M"]], t("shortcut_mute")),
                row(&[&["Z"]], t("shortcut_fit_fill")),
                row(&[&["enter"]], t("shortcut_feed_watch")),
            ],
        ),
        (
            "message-square",
            t("shortcuts_chat"),
            vec![row(&[&["enter"]], t("shortcut_send"))],
        ),
    ]
}

fn kbd(text: SharedString) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(26.))
        .h(px(26.))
        .px(px(8.))
        .rounded(px(7.))
        .border_1()
        .border_b_2()
        .border_color(theme::ink(0.13))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::sheen(0.15), 0.),
            gpui::linear_color_stop(theme::sheen(0.05), 1.),
        ))
        .font_family(theme::FONT_MONO)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text())
        .child(text)
}

fn keys(alternatives: Vec<Vec<SharedString>>) -> impl IntoElement {
    let mut line = div().flex().flex_none().items_center().gap(px(4.));
    for (i, chord) in alternatives.into_iter().enumerate() {
        if i > 0 {
            line = line.child(
                div()
                    .px(px(2.))
                    .text_xs()
                    .text_color(theme::dim())
                    .child("/"),
            );
        }
        for (j, key) in chord.into_iter().enumerate() {
            if j > 0 {
                line = line.child(div().text_xs().text_color(theme::dim()).child("+"));
            }
            line = line.child(kbd(key));
        }
    }
    line
}

fn section(icon: &'static str, title: SharedString, rows: Vec<Row>) -> AnyElement {
    let lines = rows
        .into_iter()
        .map(|r| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .min_h(px(40.))
                .py(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(theme::text())
                        .child(r.what),
                )
                .child(keys(r.keys))
                .into_any_element()
        })
        .collect();
    let list = crate::pages::settings::group(lines);
    div()
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(ui::icon(icon, 14.).text_color(theme::accent()))
                .child(widgets::caps_label(title)),
        )
        .child(list)
        .into_any_element()
}

/// The help dialog; `on_close` runs for the close button and a click outside.
pub fn dialog(on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static) -> impl IntoElement {
    let on_close = std::rc::Rc::new(on_close);
    let mut sections = sections().into_iter();
    let mut left = div().flex().flex_col().flex_1().min_w_0().gap(px(20.));
    let mut right = div().flex().flex_col().flex_1().min_w_0().gap(px(20.));
    // General and the player on the left; the live page, the feed and the chat on the right.
    for _ in 0..2 {
        if let Some((icon, title, rows)) = sections.next() {
            left = left.child(section(icon, title, rows));
        }
    }
    for (icon, title, rows) in sections {
        right = right.child(section(icon, title, rows));
    }
    let close = on_close.clone();
    let header = div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .child(crate::pages::settings::glow_tile("keyboard", 40.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(t("shortcuts_title")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::dim())
                        .child(t("shortcuts_hint")),
                ),
        )
        .child(
            widgets::icon_button("shortcuts-close", "x", t("close"))
                .on_click(move |_, window, cx| close(window, cx)),
        );
    let card = theme::float_pane_r(theme::R_PANEL + 2.)
        .id("shortcuts-card")
        .w(px(760.))
        .max_w_full()
        .max_h_full()
        .overflow_y_scroll()
        .p(px(theme::S6))
        // Clicks inside stay inside.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(header)
                .child(widgets::divider())
                .child(div().flex().gap(px(theme::S8)).child(left).child(right)),
        );
    div()
        .id("shortcuts-scrim")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(px(theme::S6))
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            on_close(window, cx)
        })
        .child(theme::veil())
        .child(widgets::pop_in("shortcuts-pop", card))
}
