//! A sound's screen: header, card, and the checkout in the foot's place (currency picker and a play button that
//! says why it can't play).

use super::*;

impl BlerpChannel {
    /// The header: back, title, and "More options" (Blerp's page, the link).
    pub(super) fn sound_header(&self, sound: &BlerpSound, cx: &mut Context<Self>) -> AnyElement {
        let more_open = self.panel.more_open;
        let page = self
            .info
            .as_ref()
            .and_then(|i| api::sound_page_url(i, sound))
            .unwrap_or_else(|| format!("{SITE}/soundbites/{}", path_segment(&sound.id)));
        let copied = self
            .panel
            .copied
            .is_some_and(|at| at.elapsed() < Duration::from_millis(2500));
        let mut head = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .py(px(4.))
            .bg(hex(C9))
            .child(
                icon_button("blerp-back", "arrow-left", 22.).on_click(cx.listener(
                    |c, _: &ClickEvent, _, cx| {
                        c.panel.preview = None;
                        c.go(c.panel.back.clone(), cx)
                    },
                )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("blerp_play_a_sound")),
            )
            .child(
                icon_button("blerp-more", "ellipsis-vertical", 24.)
                    .when(more_open, |d| d.bg(hex(C7)))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("blerp_more_options"))
                            .build(window, cx)
                    })
                    .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                        c.panel.more_open = !c.panel.more_open;
                        cx.notify();
                    })),
            );
        if more_open {
            let item = |id: &'static str, icon: &'static str, label: SharedString| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(34.))
                    .px(px(12.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .hover(|s| s.bg(white(0.08)))
                    .child(ui::icon(icon, 16.).text_color(gpui::white()))
                    .child(label)
            };
            let open_page = page.clone();
            // Deferred so it draws over the sound's card below the header.
            head = head.child(
                gpui::deferred(
                    div()
                        .absolute()
                        .top(px(36.))
                        .right(px(6.))
                        .w(px(200.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(hex(C8))
                        .border_1()
                        .border_color(white(0.08))
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::black().opacity(0.4),
                            offset: gpui::point(px(0.), px(8.)),
                            blur_radius: px(20.),
                            spread_radius: px(0.),
                        }])
                        .occlude()
                        .on_mouse_down_out(cx.listener(|c, _, _, cx| {
                            c.panel.more_open = false;
                            cx.notify();
                        }))
                        .child(
                            item("blerp-more-site", "external-link", t("blerp_view_on_blerp"))
                                .on_click(cx.listener(move |c, _: &ClickEvent, window, cx| {
                                    c.panel.more_open = false;
                                    Self::open_site(&open_page, window);
                                    cx.notify();
                                })),
                        )
                        .child(
                            item(
                                "blerp-more-copy",
                                if copied { "check" } else { "copy" },
                                if copied {
                                    t("blerp_copied")
                                } else {
                                    t("blerp_copy_link")
                                },
                            )
                            .on_click(cx.listener(
                                move |c, _: &ClickEvent, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        page.clone(),
                                    ));
                                    c.panel.copied = Some(Instant::now());
                                    cx.spawn(async move |this, cx| {
                                        cx.background_executor()
                                            .timer(Duration::from_millis(2500))
                                            .await;
                                        let _ = this.update(cx, |_, cx| cx.notify());
                                    })
                                    .detach();
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .with_priority(1),
            );
        }
        head.into_any_element()
    }

    /// A sound's screen: its card (the "engaging" face while it's being sent) and the checkout in the foot's place.
    pub(super) fn sound_screen(
        &mut self,
        sound: &BlerpSound,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let sending = self.panel.sending.as_deref() == Some(sound.id.as_str());
        let cooling = self
            .info
            .as_ref()
            .is_some_and(|i| i.cooldown_left_secs(extra::now_ms()) > 0);
        if cooling && !self.panel.cooldown_ticking {
            self.panel.cooldown_ticking = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let _ = this.update(cx, |c, cx| {
                    c.panel.cooldown_ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let card = if sending {
            let face = self.picture(ENGAGING_GIF, cx);
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(232.))
                .h(px(232.))
                .mx_auto()
                .children(face.map(|f| f.h(px(160.)).object_fit(ObjectFit::Contain)))
                .into_any_element()
        } else {
            self.list_row(0, sound, false, cx)
        };
        let body = div()
            .id("blerp-sound-screen")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .py(px(16.))
            .px(px(8.))
            .overflow_y_scroll()
            .child(card)
            .into_any_element();
        (body, self.checkout(sound, cx))
    }

    /// Why the play button can't play now (in the extension's order), or `None` when it can.
    fn blocked(&self, sound: &BlerpSound) -> Option<(SharedString, Option<SharedString>)> {
        let info = self.info.as_ref();
        let label = self.points_label();
        let points_off = info.is_none_or(|i| i.points_disabled);
        let balance = info.and_then(|i| i.points);
        if !self.signed_in() {
            return Some((t("blerp_login_to_play"), None));
        }
        if self.panel.sending.as_deref() == Some(sound.id.as_str()) {
            return Some((t("blerp_engaging"), None));
        }
        if let Some(info) = info {
            let left = info.cooldown_left_secs(extra::now_ms());
            if left > 0 {
                let secs = |ms: Option<u64>| format!("{}", ms.unwrap_or(0) as f64 / 1000.);
                return Some((
                    tf("blerp_on_cooldown", &[&left]),
                    Some(tf(
                        "blerp_cooldown_tip",
                        &[
                            &secs(info.channel_cooldown_ms),
                            &secs(info.user_cooldown_ms),
                        ],
                    )),
                ));
            }
            if info.paused {
                return Some((t("blerp_paused"), None));
            }
            if info.online == Some(false) {
                let own = info.viewer_id.is_some() && info.viewer_id == info.owner_id;
                return Some((
                    if own {
                        t("blerp_own_offline")
                    } else {
                        tf("blerp_offline", &[&self.streamer_name()])
                    },
                    None,
                ));
            }
        }
        if sound.kind != BlerpKind::Sound {
            return Some((t("blerp_beets_site"), None));
        }
        if points_off || sound.points_cost.is_none() {
            return Some((tf("blerp_points_turned_off", &[&label]), None));
        }
        if !sound.can_play {
            return Some((t("blerp_cant_play"), None));
        }
        if let (Some(cost), Some(balance)) = (sound.points_cost, balance)
            && balance < cost
        {
            return Some((tf("blerp_balance_low", &[&label]), None));
        }
        None
    }

    /// The checkout (in the foot's place): "Use Points" with what's left, and the play button.
    fn checkout(&mut self, sound: &BlerpSound, cx: &mut Context<Self>) -> AnyElement {
        let signed_in = self.signed_in();
        let label = self.points_label();
        let info = self.info.as_ref();
        let balance = info.and_then(|i| i.points);
        let cost = sound.points_cost;
        let sending = self.panel.sending.as_deref() == Some(sound.id.as_str());
        let pay_open = self.panel.pay_open;
        // "Use Points" (the name bold), and under it what's left after, or how short it is.
        let use_text = tf("blerp_use", &[&label]);
        let bold = use_text
            .find(label.as_ref())
            .map(|at| at..at + label.len())
            .unwrap_or(0..0);
        let sub: Option<SharedString> = match (signed_in, cost, balance) {
            (true, Some(cost), Some(balance)) if balance >= cost => {
                Some(tf("blerp_n_left", &[&grouped(balance - cost)]))
            }
            (true, Some(_), Some(balance)) => Some(tf("blerp_not_enough", &[&grouped(balance)])),
            _ => None,
        };
        let short = matches!((cost, balance), (Some(c), Some(b)) if b < c);
        let picker = div()
            .id("blerp-pay")
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(44.))
            .pl(px(14.))
            .pr(px(12.))
            .py(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(white(if pay_open { 0.6 } else { 0.22 }))
            .bg(white(0.04))
            .cursor_pointer()
            .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                c.panel.pay_open = !c.panel.pay_open;
                cx.notify();
            }))
            .child(mark(POINTS_ICON, 20., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(white(0.62))
                            .truncate()
                            .child(
                                gpui::StyledText::new(use_text.to_string()).with_highlights([(
                                    bold,
                                    gpui::HighlightStyle {
                                        font_weight: Some(FontWeight::SEMIBOLD),
                                        color: Some(gpui::white()),
                                        ..Default::default()
                                    },
                                )]),
                            ),
                    )
                    .children(sub.map(|s| {
                        div()
                            .text_size(px(12.))
                            .text_color(if short { hex(0xFF5C8A) } else { white(0.62) })
                            .truncate()
                            .child(s)
                    })),
            )
            .child(
                ui::icon("chevron-down", 16.)
                    .text_color(gpui::white())
                    .when(pay_open, |i| {
                        i.with_transformation(gpui::Transformation::rotate(gpui::radians(
                            std::f32::consts::PI,
                        )))
                    }),
            );
        let mut pick_row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(4.))
            .child(picker);
        // Signed out, the price shows beside it.
        if !signed_in && let Some(cost) = cost {
            pick_row = pick_row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(mark(POINTS_ICON, 16., cx))
                    .child(grouped(cost)),
            );
        }
        // The currencies: points (usable here), Beets (shown, paid only on Blerp's own page).
        let options = pay_open.then(|| {
            let option = |id: &'static str, on: bool| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(44.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .when(on, |d| d.bg(white(0.08)))
            };
            let mut list = div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(4.))
                .rounded(px(12.))
                .bg(hex(C8))
                .border_1()
                .border_color(white(0.12))
                .child(
                    option("blerp-pay-points", true)
                        .cursor_pointer()
                        .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                            c.panel.pay_open = false;
                            cx.notify();
                        }))
                        .child(mark(POINTS_ICON, 18., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(label.clone()),
                                )
                                .children(balance.filter(|_| signed_in).map(|b| {
                                    div()
                                        .text_size(px(12.))
                                        .text_color(white(0.62))
                                        .child(tf("blerp_balance", &[&grouped(b)]))
                                })),
                        )
                        .children(cost.map(|c| {
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(grouped(c))
                        }))
                        .child(ui::icon("check", 16.).text_color(gpui::white())),
                );
            if let Some(beets) = sound.beets_cost {
                list = list.child(
                    option("blerp-pay-beets", false)
                        .opacity(0.5)
                        .child(mark(BEET_ICON, 18., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t("blerp_beets")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(white(0.62))
                                        .child(t("blerp_beets_site")),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(grouped(beets)),
                        ),
                );
            }
            list
        });
        // The button says why it can't play, as the extension's does (the reason also as its tooltip).
        let blocked = self.blocked(sound);
        let ready = blocked.is_none();
        let text: SharedString = match &blocked {
            Some((text, _)) => text.clone(),
            None => tf("blerp_play_for", &[&grouped(cost.unwrap_or(0)), &label]),
        };
        let tip = blocked
            .as_ref()
            .map(|(text, tip)| tip.clone().unwrap_or(text.clone()));
        let play_sound = sound.clone();
        let shaking = self
            .panel
            .shake
            .is_some_and(|at| at.elapsed() < Duration::from_millis(600));
        let shake_seq = self.panel.shake_seq;
        let mut button = div()
            .id("blerp-play")
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .w_full()
            .min_h(px(44.))
            .px(px(12.))
            .rounded(px(12.))
            .bg(hex(NOT_BLACK))
            .text_color(gpui::black())
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_center()
            .when(sending, |d| d.child(ui::spinner("blerp-sending", 14.)))
            .child(text);
        if ready {
            button = button
                .cursor_pointer()
                .hover(|s| s.bg(gpui::white()))
                .on_click(cx.listener(move |c, _: &ClickEvent, _, cx| {
                    c.play(&play_sound, play_sound.points_cost.unwrap_or(0), cx)
                }));
        } else {
            button = button.opacity(0.5);
            if let Some(tip) = tip {
                button = button.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                });
            }
        }
        // A failed play shakes its button (the extension's headshake).
        let button: AnyElement = match shaking {
            true => button
                .with_animation(
                    ("blerp-shake", shake_seq as usize),
                    gpui::Animation::new(Duration::from_millis(500)),
                    |el, t| {
                        let x = (t * std::f32::consts::PI * 6.).sin() * 6. * (1. - t);
                        el.ml(px(x)).mr(px(-x))
                    },
                )
                .into_any_element(),
            false => button.into_any_element(),
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(14.))
            .rounded_t(px(12.))
            .bg(hex(C9))
            .shadow(vec![gpui::BoxShadow {
                color: gpui::black().opacity(0.25),
                offset: gpui::point(px(0.), px(-2.)),
                blur_radius: px(4.),
                spread_radius: px(0.),
            }])
            .children(options)
            .child(pick_row)
            .child(button)
            .into_any_element()
    }
}
