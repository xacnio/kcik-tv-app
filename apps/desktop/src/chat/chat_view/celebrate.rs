//! Subscription celebrations: a banner offers to share a milestone; "Share" sends the next message with the
//! `consume` action instead of as a normal message, and closing keeps it behind a button in the message box.

use super::ChatPanel;
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Transformation, Window, div, prelude::*, px, radians,
};
use kciktv_core::api_chat::Celebration;
use std::time::{Duration, Instant};

const GOLD: u32 = 0xffc53d;

fn months(c: &Celebration) -> i64 {
    c.metadata.total_months.unwrap_or(1).max(1)
}

impl ChatPanel {
    /// Takes the first waiting celebration from the user's standing (or none).
    pub(super) fn set_celebration(&mut self, celebration: Option<Celebration>) {
        self.celebration_banner = celebration.is_some();
        self.celebration = celebration;
        self.celebrating = false;
        self.celebration_seq += 1;
    }

    fn celebration_title(c: &Celebration) -> SharedString {
        if c.kind == "subscription_renewed" {
            tx!(
                "celebration_banner_sub_renew_title",
                "You're celebrating your subscription renewal!"
            )
        } else {
            tx!("chat_celebration_generic_title", "is celebrating!")
        }
    }

    /// The banner above the message box.
    pub(super) fn celebration_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self
            .celebration
            .as_ref()
            .filter(|_| self.celebration_banner && !self.celebrating)?;
        let gold = gpui::rgb(GOLD);
        let name: SharedString = session::user()
            .map(|u| u.username)
            .unwrap_or_default()
            .into();
        let subtitle = (c.kind == "subscription_renewed").then(|| {
            txf!(
                "celebration_banner_sub_renew_duration",
                "You've been subscribed for %d months!",
                months(c)
            )
        });
        // A short swing when it appears (one-shot: a looping one would redraw the panel forever).
        let icon = ui::icon("party-popper", 20.)
            .text_color(gold)
            .with_animation(
                ("celebrate-swing", self.celebration_seq),
                Animation::new(Duration::from_millis(1100)),
                |icon, d| {
                    icon.with_transformation(Transformation::rotate(radians(
                        (d * 4. * std::f32::consts::PI).sin() * 0.26 * (1. - d),
                    )))
                },
            );
        let card = div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .p(px(theme::S3))
            .rounded(px(theme::R_MD))
            .bg(gpui::Rgba { a: 0.08, ..gold })
            .border_1()
            .border_color(gpui::Rgba { a: 0.35, ..gold })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S2))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.))
                            .rounded_full()
                            .bg(gpui::Rgba { a: 0.16, ..gold })
                            .child(icon),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(gold)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(Self::celebration_title(c)),
                            )
                            .when_some(subtitle, |d, s| {
                                d.child(div().text_xs().text_color(theme::muted()).child(s))
                            }),
                    )
                    .child(
                        widgets::icon_button(
                            "celebrate-later",
                            "x",
                            tx!("chat_celebration_later", "Later"),
                        )
                        .size(px(24.))
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, _, cx| {
                                panel.celebration_banner = false;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(theme::S2))
                    .child(
                        widgets::primary_button_icon(
                            "celebrate-share",
                            Some("party-popper"),
                            tx!("celebration_action_celebrate", "Share"),
                        )
                        .flex_1()
                        .h(px(30.))
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, window, cx| panel.start_celebrating(window, cx),
                        )),
                    )
                    .child(
                        widgets::ghost_button(
                            "celebrate-dismiss",
                            None,
                            tx!("celebration_action_dismiss", "Dismiss"),
                        )
                        .h(px(30.))
                        .on_click(
                            cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.dismiss_celebration(cx)
                            }),
                        ),
                    ),
            );
        Some(widgets::pop_in(
            ("celebrate-pop", self.celebration_seq),
            card,
        ))
    }

    /// While sharing: what the next message does, and a way out.
    pub(super) fn celebration_context(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.celebration.as_ref().filter(|_| self.celebrating)?;
        let channel = self
            .target
            .as_ref()
            .map(|t| t.slug.clone())
            .unwrap_or_default();
        let gold = gpui::rgb(GOLD);
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .px(px(theme::S2))
                .py(px(6.))
                .rounded(px(theme::R_SM))
                .bg(gpui::Rgba { a: 0.08, ..gold })
                .border_l_2()
                .border_color(gold)
                .text_xs()
                .child(ui::icon("party-popper", 13.).text_color(gold))
                .child(div().flex_1().min_w_0().child(txf!(
                    "celebration_context_info_sub",
                    "Notify that you subscribed to %1$s for %2$d months",
                    channel,
                    months(c)
                )))
                .child(
                    div()
                        .id("celebrate-exit")
                        .cursor_pointer()
                        .child(ui::icon("x", 14.).text_color(theme::muted()))
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            // Back to "later": the button in the message box brings it back.
                            panel.celebrating = false;
                            panel.celebration_banner = false;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    /// The button in the message box that brings a postponed celebration back.
    pub(super) fn celebration_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.celebration
            .as_ref()
            .filter(|_| !self.celebration_banner && !self.celebrating)?;
        Some(
            widgets::icon_button(
                "celebrate-open",
                "party-popper",
                tx!(
                    "celebration_context_title",
                    "Share subscription celebration"
                ),
            )
            .size(px(30.))
            .text_color(gpui::rgb(GOLD))
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                panel.celebration_banner = true;
                panel.celebration_seq += 1;
                cx.notify();
            }))
            .into_any_element(),
        )
    }

    fn start_celebrating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.celebrating = true;
        self.celebration_banner = false;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    fn dismiss_celebration(&mut self, cx: &mut Context<Self>) {
        let (Some(c), Some(chatroom)) = (
            self.celebration.clone(),
            self.target.as_ref().map(|t| t.chatroom_id),
        ) else {
            return;
        };
        self.set_celebration(None);
        self.act(
            async move {
                rt::api()
                    .celebration_action(chatroom, &c.id, "dismiss", None)
                    .await
            },
            |panel, result, cx| {
                if let Err(e) = result {
                    log::warn!("dismissing a celebration failed: {e}");
                    panel.flash(
                        tx!(
                            "chat_celebration_failed",
                            "Couldn't update the celebration."
                        ),
                        true,
                    );
                }
                cx.notify();
            },
            cx,
        );
        cx.notify();
    }

    /// Sends `text` as the celebration; on failure the text comes back and the celebration stays ready.
    pub(super) fn send_celebration(
        &mut self,
        chatroom: i64,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self.celebration.clone() else {
            self.celebrating = false;
            return;
        };
        self.sending = true;
        self.send_error = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let body = text.clone();
        let work = rt::spawn(async move {
            rt::api()
                .celebration_action(chatroom, &c.id, "consume", Some(&body))
                .await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |panel, window, cx| {
                panel.sending = false;
                match result {
                    Some(Ok(())) => {
                        panel.set_celebration(None);
                        panel.last_sent = Some(Instant::now());
                        panel.jump_to_bottom(cx);
                    }
                    other => {
                        let e = match other {
                            Some(Err(e)) => SharedString::from(e.to_string()),
                            _ => tx!("chat_err_cancelled", "Cancelled"),
                        };
                        log::warn!("sharing a celebration failed: {e}");
                        panel.send_error = Some(e);
                        if panel.input.read(cx).value().is_empty() {
                            panel
                                .input
                                .update(cx, |input, cx| input.set_value(text, window, cx));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
