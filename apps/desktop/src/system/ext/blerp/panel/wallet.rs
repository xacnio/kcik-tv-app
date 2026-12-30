//! The wallet (the extension's Wallet tab): the account and its balances (display only: nothing is bought or
//! gifted here), Help and Log out; signed out, why to log in.

use super::*;

impl BlerpChannel {
    pub(super) fn wallet_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let signed_in = self.signed_in();
        let col = div()
            .id("blerp-wallet")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .bg(hex(C10))
            .overflow_y_scroll();
        if !signed_in {
            let url = self.info.as_ref().map(|i| i.url.clone());
            let logo = images::get(LOGO, cx);
            return col
                .relative()
                .pt(px(100.))
                .px(px(8.))
                .child(
                    div().absolute().top(px(12.)).right(px(12.)).child(
                        icon_button("blerp-wallet-close", "x", 30.)
                            .size(px(40.))
                            .on_click(
                                cx.listener(|c, _: &ClickEvent, _, cx| c.go(Screen::Home, cx)),
                            ),
                    ),
                )
                .children(logo.map(|l| {
                    img(l)
                        .max_w(px(200.))
                        .w(px(200.))
                        .h(px(60.))
                        .p(px(16.))
                        .object_fit(ObjectFit::Contain)
                }))
                .child(
                    div()
                        .max_w(gpui::relative(0.96))
                        .mt(px(8.))
                        .mx(px(12.))
                        .text_size(px(18.))
                        .line_height(px(25.))
                        .text_center()
                        .text_color(gpui::white())
                        .child(tf("blerp_wallet_signed_out", &[&self.streamer_name()])),
                )
                .child(div().mt(px(32.)).child(
                    login_button("blerp-wallet-login", t("blerp_login")).on_click(cx.listener(
                        move |c, _: &ClickEvent, window, cx| {
                            c.panel.login_asked = true;
                            session::sign_in(url.as_deref(), Self::near(window));
                            cx.notify();
                        },
                    )),
                ))
                .into_any_element();
        }
        let info = self.info.as_ref();
        let name = info
            .and_then(|i| i.signed_in_as.clone())
            .unwrap_or_default();
        let avatar = info
            .and_then(|i| i.avatar.clone())
            .unwrap_or_else(|| NO_AVATAR.into());
        let profile = format!("{SITE}/u/{}", path_segment(&name));
        let points_off = info.is_none_or(|i| i.points_disabled);
        let points = info.and_then(|i| i.points);
        let beets = info.and_then(|i| i.beets);
        let wallet = info.and_then(|i| i.wallet);
        let label = self.points_label();
        let earns = info.is_some_and(|i| i.watch_earn_on);
        let beets_off = info.is_some_and(|i| i.beets_disabled);
        let credits = info.and_then(|i| i.channel_credits);
        let credits_on = info.is_some_and(|i| i.credits_enabled);
        let row = |first: bool,
                   icon: AnyElement,
                   title: SharedString,
                   sub: SharedString,
                   value: Option<i64>| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(56.))
                .py(px(8.))
                .when(!first, |d| {
                    d.border_t_1().border_color(hex(C6).opacity(0.45))
                })
                .child(
                    div()
                        .size(px(20.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(title),
                        )
                        .child(div().text_size(px(12.)).text_color(hex(C5)).child(sub)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(grouped(value.unwrap_or(0))),
                )
        };
        let mut card = div()
            .w_full()
            .max_w(px(360.))
            .flex()
            .flex_col()
            .px(px(12.))
            .py(px(4.))
            .rounded(px(12.))
            .bg(hex(C7))
            .border_1()
            .border_color(hex(C6).opacity(0.45))
            .child(row(
                true,
                ui::icon("refresh-cw", 20.)
                    .text_color(hex(C3))
                    .into_any_element(),
                label.clone(),
                if points_off {
                    t("blerp_off_here")
                } else if earns {
                    t("blerp_wallet_points_hint")
                } else {
                    t("blerp_spend_here")
                },
                points,
            ));
        // Beets while enabled (or nonzero); channel credits likewise.
        if !beets_off || beets.is_some_and(|b| b > 0) {
            card = card.child(row(
                false,
                mark(BEET_ICON, 20., cx),
                t("blerp_beets"),
                if beets_off {
                    t("blerp_off_here")
                } else {
                    t("blerp_beets_hint")
                },
                beets,
            ));
        }
        if credits_on || credits.is_some_and(|c| c > 0) {
            card = card.child(row(
                false,
                ui::icon("coins", 20.)
                    .text_color(hex(C3))
                    .into_any_element(),
                t("blerp_channel_credits"),
                t("blerp_channel_credits_hint"),
                credits,
            ));
        }
        if wallet.is_some_and(|w| w > 0) {
            card = card.child(row(
                false,
                ui::icon("wallet", 20.)
                    .text_color(hex(C3))
                    .into_any_element(),
                t("blerp_community_wallet"),
                t("blerp_community_hint"),
                wallet,
            ));
        }
        // "What are these?", inside the card (the extension's <details>).
        let open = self.panel.what_open;
        let mut what = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(hex(C6).opacity(0.45))
            .text_size(px(12.))
            .text_color(hex(TEXT2))
            .child(
                div()
                    .id("blerp-what")
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_h(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.text_color(gpui::white()))
                    .child(t("blerp_what_are_these"))
                    .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                        c.panel.what_open = !c.panel.what_open;
                        cx.notify();
                    })),
            );
        if open {
            let para = |title: SharedString, text: SharedString| {
                div().mt(px(8.)).line_height(px(17.)).child(
                    gpui::StyledText::new(format!("{title}: {text}")).with_highlights([(
                        0..title.len(),
                        gpui::HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            color: Some(gpui::white()),
                            ..Default::default()
                        },
                    )]),
                )
            };
            what = what
                .pb(px(8.))
                .child(para(
                    label.clone(),
                    if earns {
                        tf("blerp_what_points", &[&label])
                    } else {
                        tf("blerp_what_points_spend", &[&label])
                    },
                ))
                .child(para(t("blerp_beets"), t("blerp_what_beets")));
            if wallet.is_some_and(|w| w > 0) {
                what = what.child(para(t("blerp_community_wallet"), t("blerp_what_wallet")));
            }
        }
        card = card.child(what);
        let inner = div()
            .w(gpui::relative(0.9))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .id("blerp-wallet-user")
                    .w_full()
                    .flex()
                    .items_center()
                    .p(px(8.))
                    .mb(px(10.))
                    .cursor_pointer()
                    .on_click(move |_, window, _| Self::open_site(&profile, window))
                    .child(
                        div()
                            .size(px(32.))
                            .mr(px(8.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_color(gpui::white())
                            .overflow_hidden()
                            .bg(hex(C7))
                            .children(images::get(&avatar, cx).map(|i| {
                                img(i)
                                    .size_full()
                                    .rounded_full()
                                    .object_fit(ObjectFit::Cover)
                            })),
                    )
                    .child(
                        div()
                            .max_w(px(150.))
                            .truncate()
                            .text_size(px(16.))
                            .hover(|s| s.underline())
                            .child(name),
                    ),
            )
            .child(card)
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(px(8.))
                    .pt(px(16.))
                    .child(
                        secondary_button("blerp-help", Some("discord"), t("blerp_help")).on_click(
                            |_, window, _| Self::open_site(&format!("{SITE}/contact"), window),
                        ),
                    )
                    .child(
                        secondary_button("blerp-logout", Some("log-out"), t("blerp_log_out"))
                            .on_click(cx.listener(|c, _: &ClickEvent, _, cx| {
                                session::forget_session();
                                c.refresh_lookup(cx);
                                c.go(Screen::Home, cx);
                            })),
                    ),
            );
        col.pt(px(30.)).pb(px(80.)).child(inner).into_any_element()
    }
}
