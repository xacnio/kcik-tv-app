//! The captions drawer under the messages: what the stream says, sentence by sentence as the player reaches
//! it, with translations; it follows the newest line unless scrolled up.

use super::{ChatPanel, Sheet};
use crate::player::captions::{self, Line, Status};
use crate::system::i18n::{t, tf};
use crate::player::player_prefs;
use crate::player::player_view::language_name;
use crate::{ui::theme, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ParentElement, ScrollHandle, Styled, div,
    prelude::*, px,
};
use gpui_component::switch::Switch;
use std::time::Duration;

/// Sentences kept in the drawer.
const LINES: usize = 200;
/// How often the drawer looks for new lines.
const EVERY: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(super) struct Transcript {
    scroll: ScrollHandle,
    /// What the drawer last showed ([`captions::transcript_mark`]).
    mark: (u64, usize, u64),
    /// The redraw loop runs.
    ticking: bool,
}

impl ChatPanel {
    pub(super) fn captions_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.tick_transcript(cx);
        let prefs = player_prefs::get();
        if !prefs.captions {
            return div()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .child(widgets::notice(
                    "captions",
                    theme::muted(),
                    t("transcript_off"),
                ))
                .child(
                    div().flex().child(
                        widgets::primary_button_icon(
                            "transcript-captions-on",
                            Some("captions"),
                            t("transcript_turn_on"),
                        )
                        .h(px(30.))
                        .on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| {
                                player_prefs::update(|p| p.captions = true);
                                captions::retry();
                                crate::player::models::ask_for_speech(cx);
                                cx.notify();
                            },
                        )),
                    ),
                )
                .into_any_element();
        }

        // Follow the newest line, unless the user scrolled up to read.
        let mark = captions::transcript_mark();
        let scroll = &self.transcript.scroll;
        let at_bottom = scroll.offset().y <= -scroll.max_offset().height + px(24.);
        if mark != self.transcript.mark {
            self.transcript.mark = mark;
            if at_bottom {
                scroll.scroll_to_bottom();
            }
        }

        let lines = captions::transcript(LINES);
        let to = captions::translating_to();
        let from = captions::heard_language();
        let languages = match (&from, &to) {
            (Some(from), Some(to)) => format!("{} → {}", language_name(from), language_name(to)),
            (Some(from), None) => language_name(from).to_string(),
            (None, Some(to)) => format!("→ {}", language_name(to)),
            (None, None) => String::new(),
        };
        let translating = prefs.translate;
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S2))
            .pb(px(theme::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(theme::muted())
                    .child(languages),
            )
            .child(div().text_xs().text_color(theme::muted()).child(tf(
                "translate_menu",
                &[&language_name(&crate::player::translate::target())],
            )))
            .child(
                Switch::new("transcript-translate")
                    .checked(translating)
                    .on_click(cx.listener(move |_, on: &bool, _, cx| {
                        let on = *on;
                        player_prefs::update(|p| p.translate = on);
                        crate::player::translate::reset();
                        crate::player::translate_local::retry();
                        if on {
                            crate::player::models::ask_for_translation(cx);
                        }
                        cx.notify();
                    })),
            );

        let mut feed = div().flex().flex_col().gap(px(theme::S3));
        if lines.is_empty() {
            let note = match captions::status() {
                Status::NoModel => t("captions_no_model"),
                Status::NoLightModel => t("captions_no_light_model"),
                Status::Starting => t("captions_starting"),
                Status::Failed(e) => tf("captions_failed_detail", &[&e]),
                _ => t("transcript_waiting"),
            };
            feed = feed.child(
                div()
                    .py(px(theme::S4))
                    .text_sm()
                    .text_color(theme::muted())
                    .text_center()
                    .child(note),
            );
        }
        for (i, line) in lines.into_iter().enumerate() {
            feed = feed.child(line_view(i, line));
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(bar)
            .child(
                div()
                    .id("transcript-feed")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.transcript.scroll)
                    .child(feed),
            )
            .into_any_element()
    }

    /// Redraws the drawer while it is open, when its lines change.
    fn tick_transcript(&mut self, cx: &mut Context<Self>) {
        if self.transcript.ticking {
            return;
        }
        self.transcript.ticking = true;
        cx.spawn(async move |panel, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let open = panel.update(cx, |panel, cx| {
                    if panel.sheet != Some(Sheet::Captions) {
                        panel.transcript.ticking = false;
                        return false;
                    }
                    if captions::transcript_mark() != panel.transcript.mark {
                        cx.notify();
                    }
                    true
                });
                if !matches!(open, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

/// One sentence: as said (dimmer while Whisper may still change it), its translation under it.
fn line_view(i: usize, line: Line) -> AnyElement {
    div()
        .id(("transcript-line", i))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_sm()
                .text_color(if line.settled {
                    theme::text()
                } else {
                    theme::muted()
                })
                .child(line.text),
        )
        .when_some(line.translation, |d, translation| {
            d.child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::accent())
                    .child(translation),
            )
        })
        .into_any_element()
}
