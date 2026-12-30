//! "Keep playing?": closing the window during playback asks whether to keep playing in the tray, pause
//! there, or quit. "Don't ask again" saves the answer; the root draws the prompt.

use crate::system::i18n::t;
use crate::system::tray::PlayingClose;
use crate::{ui::theme, ui::widgets};
use gpui::prelude::*;
use gpui::{App, FontWeight, Window, div, px};
use gpui_component::Sizable;
use std::sync::atomic::{AtomicBool, Ordering};

static OPEN: AtomicBool = AtomicBool::new(false);
static REMEMBER: AtomicBool = AtomicBool::new(false);

pub fn ask(cx: &mut App) {
    REMEMBER.store(false, Ordering::Relaxed);
    OPEN.store(true, Ordering::Relaxed);
    cx.refresh_windows();
}

fn dismiss(cx: &mut App) {
    OPEN.store(false, Ordering::Relaxed);
    cx.refresh_windows();
}

/// Does what was picked, and saves it when asked to.
fn pick(choice: PlayingClose, window: &mut Window, cx: &mut App) {
    if REMEMBER.load(Ordering::Relaxed) {
        crate::system::tray::set_playing_close(choice);
    }
    dismiss(cx);
    match choice {
        PlayingClose::Keep => {
            crate::system::tray::hide_to_tray(window, cx);
        }
        PlayingClose::Pause => {
            crate::player::media_controls::pause_playing();
            crate::system::tray::hide_to_tray(window, cx);
        }
        PlayingClose::Quit => cx.quit(),
        PlayingClose::Ask => {}
    }
}

pub fn dialog(_cx: &mut App) -> Option<impl IntoElement + use<>> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    let option = |id: &'static str,
                  icon: &'static str,
                  title: gpui::SharedString,
                  hint: gpui::SharedString,
                  choice: PlayingClose| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S3))
            .py(px(theme::S3))
            .rounded(px(theme::R_MD))
            .border_1()
            .border_color(theme::edge())
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(crate::ui::icon(icon, 18.).text_color(theme::text()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_xs().text_color(theme::muted()).child(hint)),
            )
            .on_click(move |_, window, cx| pick(choice, window, cx))
    };
    let card = theme::float_pane_r(theme::R_PANEL + 2.)
        .id("close-prompt-card")
        .w(px(420.))
        .max_w_full()
        .p(px(theme::S6))
        .flex()
        .flex_col()
        .gap(px(theme::S3))
        // Clicks inside stay inside.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .pb(px(theme::S1))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(t("close_playing_title")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(t("close_playing_hint")),
                ),
        )
        .child(option(
            "close-prompt-keep",
            "play",
            t("close_playing_keep"),
            t("close_playing_keep_hint"),
            PlayingClose::Keep,
        ))
        .child(option(
            "close-prompt-pause",
            "pause",
            t("close_playing_pause"),
            t("close_playing_pause_hint"),
            PlayingClose::Pause,
        ))
        .child(option(
            "close-prompt-quit",
            "power",
            t("close_playing_quit"),
            t("close_playing_quit_hint"),
            PlayingClose::Quit,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .pt(px(theme::S1))
                .child(
                    gpui_component::switch::Switch::new("close-prompt-remember")
                        .checked(REMEMBER.load(Ordering::Relaxed))
                        .small()
                        .on_click(|on, _, cx| {
                            REMEMBER.store(*on, Ordering::Relaxed);
                            cx.refresh_windows();
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(t("close_playing_remember")),
                )
                .child(
                    widgets::ghost_button("close-prompt-cancel", None, t("chat_cancel"))
                        .on_click(|_, _, cx| dismiss(cx)),
                ),
        );
    Some(
        div()
            .id("close-prompt-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme::S6))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| dismiss(cx))
            .child(theme::veil())
            .child(widgets::pop_in("close-prompt-pop", card)),
    )
}
