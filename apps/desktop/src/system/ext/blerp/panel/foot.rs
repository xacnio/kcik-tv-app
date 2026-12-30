//! The foot: Home and My Library on the left, the wallet pill (with the bonus) on the right; Login when signed out.

use super::*;

impl BlerpChannel {
    pub(super) fn footer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let signed_in = self.signed_in();
        let screen = self.panel.screen.clone();
        // Signed out, the library has no foot (as in the extension).
        if !signed_in && matches!(screen, Screen::Library) {
            return None;
        }
        let tab = |id: &'static str, icon: &'static str, label: SharedString, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.))
                .min_w(px(52.))
                .px(px(4.))
                .py(px(2.))
                .cursor_pointer()
                .opacity(if on { 1. } else { 0.5 })
                .hover(|s| s.opacity(if on { 1. } else { 0.8 }))
                .child(ui::icon(icon, 18.).text_color(gpui::white()))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(13.2))
                        .whitespace_nowrap()
                        .child(label),
                )
        };
        let mut foot = div()
            .flex()
            .flex_none()
            .items_center()
            .min_h(px(40.))
            .px(px(8.))
            .py(px(2.))
            .bg(hex(C9))
        // A shadow only over the signed-out foot (as in the extension).
            .when(!signed_in, |d| {
                d.shadow(vec![gpui::BoxShadow {
                    color: gpui::black().opacity(0.25),
                    offset: gpui::point(px(0.), px(-2.)),
                    blur_radius: px(4.),
                    spread_radius: px(0.),
                }])
            })
            .child(
                tab(
                    "blerp-tab-home",
                    "house",
                    t("blerp_home"),
                    matches!(screen, Screen::Home | Screen::Sound(_)),
                )
                .on_click(cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Home, cx))),
            );
        if signed_in {
            foot = foot.child(
                tab(
                    "blerp-tab-library",
                    "heart",
                    t("blerp_my_library"),
                    matches!(screen, Screen::Library),
                )
                .min_w(px(68.))
                .px(px(2.))
                .on_click(cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Library, cx))),
            );
        }
        foot = foot.child(div().flex_1());
        if !signed_in {
            let url = self.info.as_ref().map(|i| i.url.clone());
            let asked = self.panel.login_asked;
            return Some(
                foot.child(
                    login_button(
                        "blerp-login",
                        if asked {
                            t("blerp_finish_login")
                        } else {
                            t("blerp_login")
                        },
                    )
                    .when(asked, |d| d.w(px(108.)))
                    .on_click(cx.listener(
                        move |c, _: &ClickEvent, window, cx| {
                            if c.panel.login_asked {
                                // Back from Blerp's page: the channel is asked again (the session it left).
                                c.refresh_lookup(cx);
                            } else {
                                c.panel.login_asked = true;
                                session::sign_in(url.as_deref(), Self::near(window));
                                // Asked again a little later too (the extension refetches after 5 s).
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(Duration::from_secs(5)).await;
                                    let _ = this.update(cx, |c, cx| c.refresh_lookup(cx));
                                })
                                .detach();
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element(),
            );
        }
        let info = self.info.as_ref();
        let points_on = info.is_some_and(|i| !i.points_disabled);
        let credits = info.and_then(|i| i.channel_credits).unwrap_or(0);
        let show_credits = info.is_some_and(|i| i.credits_enabled) || credits > 0;
        let beets = info.and_then(|i| i.beets);
        let points = info.and_then(|i| i.points).unwrap_or(0);
        let points_name = self.points_label();
        // The bonus shows as in the extension: signed in, live, points and watch-earning on.
        let claimable = info.is_some_and(|i| i.show_manual_button && i.can_claim());
        let wallet_open = matches!(screen, Screen::Wallet);
        let claimed = self
            .panel
            .claimed
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(3));
        let claim_failed = self
            .panel
            .claim_failed
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        let amount = |text: String| {
            div()
                .text_size(px(12.))
                .line_height(px(12.))
                .whitespace_nowrap()
                .text_color(gpui::white())
                .child(text)
        };
        // The extension's wallet pill: channel credits (when present), Beets, then the channel's points after a
        // rule (with the bonus to claim); a click opens the wallet.
        let mut pill = div()
            .id("blerp-wallet-pill")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .ml(px(8.))
            .min_h(px(32.))
            .px(px(7.))
            .py(px(4.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(hex(if wallet_open { C6 } else { C7 }))
            .border_1()
            .border_color(white(0.08))
            .on_click(cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Wallet, cx)));
        if show_credits {
            let tip: SharedString =
                format!("{}: {}", t("blerp_channel_credits"), grouped(credits)).into();
            pill = pill.child(
                div()
                    .id("blerp-pill-credits")
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .flex_none()
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .child(ui::icon("landmark", 16.).text_color(gpui::white()))
                    .child(amount(compact(credits))),
            );
        }
        let beets_tip: SharedString =
            format!("{}: {}", t("blerp_beets"), grouped(beets.unwrap_or(0))).into();
        pill = pill.child(
            div()
                .id("blerp-pill-beets")
                .flex()
                .items_center()
                .gap(px(3.))
                .flex_none()
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(beets_tip.clone()).build(window, cx)
                })
                .child(mark(BEET_ICON, 18., cx))
                .child(amount(match beets {
                    Some(b) => compact(b),
                    None => t("blerp_get_beets").to_string(),
                })),
        );
        if points_on {
            pill = pill.child(
                div()
                    .mx(px(1.))
                    .w(px(1.))
                    .h(px(18.))
                    .flex_none()
                    .bg(hex(C5)),
            );
            let mut seg = div()
                .id("blerp-pill-points")
                .flex()
                .items_center()
                .gap(px(3.))
                .flex_none();
            // The bonus to claim: the gift button, its "+N points" for a moment, red when it failed.
            if let Some((n, _)) = claimed {
                seg = seg.child(
                    div()
                        .px(px(2.))
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(hex(SEAFOAM))
                        .child(tf("blerp_claimed_points", &[&grouped(n)])),
                );
            } else if claimable || claim_failed {
                let claiming = self.panel.claiming;
                let bg = if claim_failed {
                    IBIS_RED
                } else if claiming {
                    POPN_YELLOW
                } else {
                    SEAFOAM
                };
                seg = seg.child(
                    div()
                        .id("blerp-claim")
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(30.))
                        .h(px(24.))
                        .rounded(px(8.))
                        .bg(hex(bg))
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::black().opacity(0.18),
                            offset: gpui::point(px(0.), px(1.)),
                            blur_radius: px(4.),
                            spread_radius: px(0.),
                        }])
                        .hover(|s| s.mt(px(-1.)).mb(px(1.)))
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(if claim_failed {
                                t("blerp_claim_live")
                            } else {
                                t("blerp_claim_tip")
                            })
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            c.claim(cx)
                        }))
                        .child(ui::icon("gift", 18.).text_color(gpui::black())),
                );
            }
            let tip: SharedString = format!("{points_name}: {}", grouped(points)).into();
            seg = seg
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(mark(POINTS_ICON, 18., cx))
                .child(amount(compact(points)).max_w(px(44.)).overflow_hidden());
            pill = pill.child(seg);
        }
        Some(foot.child(pill).into_any_element())
    }
}
