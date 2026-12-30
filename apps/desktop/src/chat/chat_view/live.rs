//! Polls and predictions: the cards over the chat (vote, bet, and for mods end / lock /
//! resolve / cancel), and the sheets that start them.

use super::ChatPanel;
use super::Load;
use super::sheets::{empty_state, input, input_icon, section, section_card};
use super::span;
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px, relative,
};
use kciktv_core::api_chat::{Prediction, PredictionVote};
use kciktv_core::format::{format_number_grouped, now_ms};
use std::time::{Duration, Instant};

const POLL_DURATIONS: &[i64] = &[30, 60, 120, 180, 300];
const POLL_DISPLAY: &[i64] = &[15, 30, 60, 120, 180, 300];
const PREDICTION_DURATIONS: &[i64] = &[30, 60, 120, 300, 600, 900];
/// Blue and pink, as on Kick.
const LEFT: u32 = 0x3b82f6;
const RIGHT: u32 = 0xec4899;

const PREDICTION_TINT: u32 = 0xa78bfa;

fn countdown(secs: i64) -> SharedString {
    let secs = secs.max(0);
    format!("{}:{:02}", secs / 60, secs % 60).into()
}

/// A card's content as the live strip shows it (the strip draws the glass around it).
fn live_card(body: gpui::Div) -> gpui::Div {
    body.flex().flex_col().w_full().min_w_0().gap(px(theme::S2))
}

/// The title with the status pill over it, and the card's buttons (the strip's tab names the kind).
fn card_head(title: &str, status: gpui::Div, actions: gpui::Div) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(px(theme::S2))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .flex_1()
                .min_w_0()
                .child(div().flex().child(status))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(19.))
                        .child(SharedString::from(title.to_string())),
                ),
        )
        .child(actions)
}

fn status_pill(icon: &str, text: SharedString, live: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .px(px(6.))
        .h(px(18.))
        .rounded_full()
        .bg(if live {
            theme::accent_soft().into()
        } else {
            theme::ink(0.08)
        })
        .border_1()
        .border_color(if live {
            theme::alpha(theme::accent_hex(), 0.3)
        } else {
            theme::edge()
        })
        .text_size(px(11.))
        .font_family(theme::FONT_MONO)
        .text_color(if live {
            theme::accent()
        } else {
            theme::muted()
        })
        .child(ui::icon(icon, 10.).text_color(if live {
            theme::accent()
        } else {
            theme::muted()
        }))
        .child(text)
}

fn small_icon_button(id: &'static str, icon: &str, tip: SharedString) -> gpui::Stateful<gpui::Div> {
    super::glass_button(id, icon, tip, false).size(px(26.))
}

impl ChatPanel {
    pub(super) fn apply_prediction(
        &mut self,
        prediction: Option<Prediction>,
        vote: Option<PredictionVote>,
    ) {
        let Some(p) = prediction else { return };
        let same = self.prediction.as_ref().is_some_and(|old| old.id == p.id);
        if !same {
            self.show_live(super::live_strip::LiveTab::Prediction);
            self.prediction_vote = None;
            self.prediction_done_at = None;
        }
        if let Some(v) = vote.or_else(|| p.user_vote.clone()) {
            self.prediction_vote = Some(v);
        }
        if p.is_finished() && self.prediction_done_at.is_none() {
            self.prediction_done_at = Some(Instant::now());
        }
        self.prediction = Some(p);
    }

    /// Drops a poll after its results were shown, and a prediction a while after it ended.
    pub(super) fn expire_live(&mut self) {
        if let Some((poll, at)) = &self.poll {
            let left = poll.remaining - at.elapsed().as_secs() as i64;
            if left + poll.result_display_duration.max(15) < 0 {
                self.poll = None;
            }
        }
        if self
            .prediction_done_at
            .is_some_and(|t| t.elapsed() > Duration::from_secs(90))
        {
            self.prediction = None;
            self.prediction_done_at = None;
        }
    }

    fn vote_poll(&mut self, option: i64, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if let Some((poll, _)) = &mut self.poll {
            poll.has_voted = true;
            poll.voted_option_id = Some(option);
        }
        self.call(
            SharedString::default(),
            async move { rt::api().vote_poll(&slug, option).await },
            cx,
        );
    }

    fn bet(&mut self, outcome: String, amount: i64, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if amount <= 0 {
            self.flash(tx!("chat_bet_enter", "Enter how many points to bet"), true);
            return;
        }
        if self.points.is_some_and(|p| amount > p) {
            self.flash(tx!("chat_bet_not_enough", "Not enough points"), true);
            return;
        }
        let id = outcome.clone();
        self.act(
            async move { rt::api().vote_prediction(&slug, &id, amount).await },
            move |panel, result, _| match result {
                Ok(()) => {
                    let before = panel
                        .prediction_vote
                        .as_ref()
                        .map(|v| v.total_vote_amount)
                        .unwrap_or(0);
                    panel.prediction_vote = Some(PredictionVote {
                        outcome_id: Some(outcome),
                        total_vote_amount: before + amount,
                    });
                    if let Some(points) = &mut panel.points {
                        *points -= amount;
                    }
                    panel.flash(
                        txf!(
                            "chat_bet_placed",
                            "Bet %s points",
                            format_number_grouped(amount)
                        ),
                        false,
                    );
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn set_prediction_state(
        &mut self,
        state: &'static str,
        winner: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(slug), Some(id)) = (self.slug(), self.prediction.as_ref().map(|p| p.id.clone()))
        else {
            return;
        };
        let ok = match state {
            "LOCKED" => tx!("chat_prediction_locked", "Prediction locked"),
            "RESOLVED" => tx!("chat_prediction_resolved", "Prediction resolved"),
            _ => tx!("chat_prediction_cancelled", "Prediction cancelled"),
        };
        self.call(
            ok,
            async move {
                rt::api()
                    .update_prediction(&slug, &id, state, winner.as_deref())
                    .await
            },
            cx,
        );
    }

    pub(super) fn poll_card(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (poll, at) = self.poll.clone()?;
        let left = poll.remaining - at.elapsed().as_secs() as i64;
        let open = left > 0;
        let total = poll.total_votes().max(0);
        let can_vote = open && !poll.has_voted && session::signed_in();

        let mut actions = div().flex().flex_none().items_center().gap(px(2.));
        if self.can_moderate() && open {
            actions = actions.child(
                small_icon_button("poll-end", "circle-x", tx!("chat_poll_end", "End poll"))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        panel.ask_confirm(
                            "poll-end",
                            tx!(
                                "delete_poll_message",
                                "Are you sure you want to end this poll?"
                            ),
                            tx!("chat_poll_end", "End poll"),
                            true,
                            |panel, cx| {
                                let Some(slug) = panel.slug() else { return };
                                panel.call(
                                    tx!("chat_poll_ended", "Poll ended"),
                                    async move { rt::api().delete_poll(&slug).await },
                                    cx,
                                );
                            },
                            cx,
                        );
                    })),
            );
        }
        let status = if open {
            status_pill("timer", countdown(left), true)
        } else {
            status_pill("check", tx!("chat_ended", "Ended"), false)
        };
        let mut body = div()
            .child(card_head(&poll.title, status, actions))
            .children(self.confirm_row("poll-end", cx));
        if open && poll.duration > 0 {
            body = body.child(widgets::progress(
                left as f32 / poll.duration as f32,
                3.,
                theme::accent(),
            ));
        }

        let best = poll.options.iter().map(|o| o.votes).max().unwrap_or(0);
        let mut options = div().flex().flex_col().gap(px(6.));
        for (i, option) in poll.options.iter().enumerate() {
            let share = if total > 0 {
                option.votes as f32 / total as f32
            } else {
                0.
            };
            let mine = poll.voted_option_id == Some(option.id);
            let winner = !open && option.votes == best && best > 0;
            let id = option.id;
            let fill = if winner || mine {
                theme::alpha(theme::accent_hex(), 0.25)
            } else {
                theme::sheen(0.08)
            };
            let mut row = div()
                .id(("poll-option", i))
                .relative()
                .h(px(32.))
                .rounded(px(10.))
                .bg(theme::field())
                .border_1()
                .border_color(if mine || winner {
                    theme::accent().into()
                } else {
                    theme::edge()
                })
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(relative(share))
                        .rounded(px(9.))
                        .bg(fill),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .text_xs()
                        .when(mine, |d| {
                            d.child(ui::icon("circle-check", 13.).text_color(theme::accent()))
                        })
                        .when(winner && !mine, |d| {
                            d.child(ui::icon("trophy", 13.).text_color(theme::accent()))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(option.label.clone()),
                        )
                        .child(
                            div()
                                .font_family(theme::FONT_MONO)
                                .text_color(theme::muted())
                                .child(format!("{:.0}%", share * 100.)),
                        )
                        .child(
                            div()
                                .text_color(theme::dim())
                                .child(format_number_grouped(option.votes)),
                        ),
                );
            if can_vote {
                row = row
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::accent()).bg(theme::hover()))
                    .on_click(
                        cx.listener(move |panel, _: &ClickEvent, _, cx| panel.vote_poll(id, cx)),
                    );
            }
            options = options.child(row);
        }
        body = body.child(options).child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_xs()
                .text_color(theme::muted())
                .child(ui::icon("users", 12.).text_color(theme::dim()))
                .child(txf!("chat_votes", "%s votes", format_number_grouped(total)))
                .when(can_vote, |d| {
                    d.child(
                        div()
                            .text_color(theme::dim())
                            .child(tx!("chat_poll_click", "· click an option to vote")),
                    )
                }),
        );
        Some(live_card(body))
    }

    /// The prediction over the chat: what it is and how it stands; betting and the mods' tools are in its drawer.
    pub(super) fn prediction_card(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let p = self.prediction.clone()?;
        if p.outcomes.len() < 2 {
            return None;
        }
        let (status, active, left_secs) = prediction_status(&p);
        let vote = self.prediction_vote.clone();
        let mut body = div().child(card_head(&p.title, status, div()));
        if active && p.duration > 0 {
            if let Some(s) = left_secs {
                body = body.child(widgets::progress(
                    s as f32 / p.duration as f32,
                    3.,
                    gpui::rgb(PREDICTION_TINT),
                ));
            }
        }
        body = body
            .child(split_bar(&p))
            .child(compact_sides(&p, vote.as_ref()));
        if let Some(line) = you_bet(&p, vote.as_ref()) {
            body = body.child(line);
        }
        let can_bet = active && session::signed_in();
        let open = cx.listener(|panel, _: &ClickEvent, _, cx| {
            panel.open_sheet(super::Sheet::Prediction, cx)
        });
        let button = if can_bet {
            widgets::primary_button_icon(
                "pred-open",
                Some("trophy"),
                tx!("chat_predict", "Predict"),
            )
        } else {
            widgets::button_icon(
                "pred-open",
                Some("chevron-up"),
                tx!("chat_prediction_details", "Details"),
            )
        };
        body = body.child(
            div()
                .flex()
                .child(button.h(px(28.)).px(px(10.)).text_xs().on_click(open)),
        );
        Some(live_card(body))
    }

    /// The amount typed in the bet field (thousands separators allowed).
    fn bet_amount(&self, cx: &gpui::App) -> i64 {
        self.forms
            .bet
            .read(cx)
            .value()
            .trim()
            .replace([',', '.', ' '], "")
            .parse::<i64>()
            .unwrap_or(0)
    }

    /// The prediction's drawer: standings with each side's top bettors, the bet and side buttons; mods' lock / resolve / cancel.
    pub(super) fn prediction_sheet(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(p) = self.prediction.clone().filter(|p| p.outcomes.len() >= 2) else {
            return empty_state(
                "trophy",
                tx!("chat_no_prediction", "No prediction right now."),
            );
        };
        let (status, active, left_secs) = prediction_status(&p);
        let vote = self.prediction_vote.clone();
        let total = p.total().max(0);
        let mut head =
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .child(card_head(&p.title, status, div()));
        if active && p.duration > 0 {
            if let Some(s) = left_secs {
                head = head.child(widgets::progress(
                    s as f32 / p.duration as f32,
                    3.,
                    gpui::rgb(PREDICTION_TINT),
                ));
            }
        }
        head = head.child(split_bar(&p));
        let mut col = div().flex().flex_col().gap(px(theme::S3)).child(head);

        let mut sides = div().flex().gap(px(theme::S2));
        for (i, o) in p.outcomes.iter().take(2).enumerate() {
            let color = if i == 0 { LEFT } else { RIGHT };
            let share = if total > 0 {
                o.total_vote_amount as f32 / total as f32
            } else {
                0.
            };
            let ratio = o.return_rate.filter(|r| *r > 0.).unwrap_or_else(|| {
                if o.total_vote_amount > 0 {
                    total as f64 / o.total_vote_amount as f64
                } else {
                    1.
                }
            });
            let won = p.winning_outcome_id.as_deref() == Some(o.id.as_str());
            let lost = p.winning_outcome_id.is_some() && !won;
            let mine = vote.as_ref().and_then(|v| v.outcome_id.as_deref()) == Some(o.id.as_str());
            let tint: gpui::Hsla = gpui::rgb(color).into();
            let mut side = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .min_w_0()
                .p(px(theme::S2))
                .rounded(px(10.))
                .bg(tint.opacity(if won { 0.2 } else { 0.08 }))
                .border_1()
                .border_color(if won || mine { tint } else { tint.opacity(0.2) })
                .when(lost, |d| d.opacity(0.6))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .when(won, |d| d.child(ui::icon("trophy", 12.).text_color(tint)))
                        .when(mine && !won, |d| {
                            d.child(ui::icon("circle-check", 12.).text_color(tint))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(tint)
                                .child(o.title.clone()),
                        ),
                )
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{:.0}%", share * 100.)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .text_xs()
                        .text_color(theme::muted())
                        .child(ui::icon("points", 11.).text_color(theme::muted()))
                        .child(format_number_grouped(o.total_vote_amount)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_xs()
                        .text_color(theme::dim())
                        .child(format!("1:{ratio:.2}"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(ui::icon("users", 10.).text_color(theme::dim()))
                                .child(o.vote_count.to_string()),
                        ),
                );
            if !o.top_users.is_empty() {
                let mut top = div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .mt(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(tint.opacity(0.2))
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::dim())
                            .child(tx!("chat_top_predictors", "Top predictors")),
                    );
                for (rank, u) in o.top_users.iter().take(5).enumerate() {
                    top = top.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_xs()
                            .child(
                                div()
                                    .w(px(10.))
                                    .flex_none()
                                    .text_color(theme::dim())
                                    .child((rank + 1).to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme::text())
                                    .child(u.username.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(if won { tint } else { theme::muted().into() })
                                    .child(kciktv_core::format::format_viewer_count(u.amount)),
                            ),
                    );
                }
                side = side.child(top);
            }
            sides = sides.child(side);
        }
        col = col.child(sides);
        if let Some(line) = you_bet(&p, vote.as_ref()) {
            col = col.child(line);
        }

        if active && !session::signed_in() {
            col = col.child(
                div()
                    .text_xs()
                    .text_color(theme::muted())
                    .child(tx!("chat_prediction_sign_in", "Sign in to bet points.")),
            );
        } else if active {
            let points = self.points;
            // Once a side is picked, more points can only go to that side.
            let locked_to = vote.as_ref().and_then(|v| v.outcome_id.clone());
            let mut chips = div().flex().flex_wrap().gap(px(6.));
            for (i, amount) in [100i64, 1_000, 5_000, 10_000, 25_000, 50_000]
                .into_iter()
                .enumerate()
            {
                let label = if amount >= 1000 {
                    format!("{}K", amount / 1000)
                } else {
                    amount.to_string()
                };
                let short_of = points.is_some_and(|p| amount > p);
                chips = chips.child(
                    widgets::chip(("bet-quick", i), label, false)
                        .h(px(26.))
                        .px(px(10.))
                        .text_xs()
                        .when(short_of, |c| c.opacity(0.4))
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            let field = panel.forms.bet.clone();
                            panel.set_input(&field, amount.to_string());
                            cx.notify();
                        })),
                );
            }
            chips = chips.child(
                widgets::chip_icon("bet-all", Some("zap"), tx!("chat_all_in", "All in"), false)
                    .h(px(26.))
                    .px(px(10.))
                    .text_xs()
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        let field = panel.forms.bet.clone();
                        let all = panel.points.unwrap_or(0).max(0);
                        panel.set_input(&field, all.to_string());
                        cx.notify();
                    })),
            );
            let mut buttons = div().flex().gap(px(theme::S2));
            for (i, o) in p.outcomes.iter().take(2).enumerate() {
                if locked_to.as_ref().is_some_and(|l| *l != o.id) {
                    continue;
                }
                let id = o.id.clone();
                let tint = gpui::rgb(if i == 0 { LEFT } else { RIGHT });
                buttons = buttons.child(
                    widgets::button(
                        ("bet", i),
                        txf!("chat_bet_on", "Bet on %s", short(&o.title)),
                    )
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .h(px(34.))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .bg(gpui::Rgba { a: 0.18, ..tint })
                    .border_color(gpui::Rgba { a: 0.6, ..tint })
                    .text_color(tint)
                    .on_click(cx.listener(
                        move |panel, _: &ClickEvent, _, cx| {
                            let amount = panel.bet_amount(cx);
                            panel.bet(id.clone(), amount, cx);
                        },
                    )),
                );
            }
            col = col.child(
                section_card("points", tx!("chat_bet_points", "Bet points"))
                    .child(div().text_xs().text_color(theme::muted()).child(txf!(
                                "chat_your_points_n",
                                "Your points: %s",
                                points
                                    .map(format_number_grouped)
                                    .unwrap_or_else(|| "—".into())
                            )))
                    .child(input_icon(&self.forms.bet, "points", 32.))
                    .child(chips)
                    .child(buttons),
            );
        }

        if self.can_moderate() && !p.is_finished() {
            let mut tools = div().flex().flex_wrap().gap(px(6.));
            if p.is_active() {
                tools = tools.child(
                    widgets::button_icon("pred-lock", Some("lock"), tx!("chat_lock", "Lock"))
                        .h(px(28.))
                        .px(px(8.))
                        .text_xs()
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.set_prediction_state("LOCKED", None, cx)
                        })),
                );
            }
            for (i, o) in p.outcomes.iter().take(2).enumerate() {
                let id = o.id.clone();
                tools = tools.child(
                    widgets::button_icon(
                        ("pred-win", i),
                        Some("trophy"),
                        txf!("chat_outcome_won", "%s won", short(&o.title)),
                    )
                    .h(px(28.))
                    .px(px(8.))
                    .text_xs()
                    .on_click(cx.listener(
                        move |panel, _: &ClickEvent, _, cx| {
                            panel.set_prediction_state("RESOLVED", Some(id.clone()), cx)
                        },
                    )),
                );
            }
            tools = tools.child(
                widgets::danger_button(
                    "pred-cancel",
                    Some("circle-x"),
                    tx!("chat_cancel", "Cancel"),
                )
                .h(px(28.))
                .px(px(8.))
                .text_xs()
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.set_prediction_state("CANCELLED", None, cx)
                })),
            );
            col = col
                .child(section_card("shield", tx!("chat_moderation", "Moderation")).child(tools));
        }
        col.into_any_element()
    }

    pub(super) fn create_poll_sheet(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.can_moderate() {
            return empty_state(
                "lock",
                tx!("chat_poll_mods_only", "Only moderators can start polls."),
            );
        }
        let mut options = div().flex().flex_col().gap(px(6.));
        for field in &self.forms.poll_options {
            options = options.child(input(field, 30.));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(
                section_card("vote", tx!("chat_question", "Question"))
                    .child(input(&self.forms.poll_title, 32.)),
            )
            .child(section_card("list", tx!("chat_poll_options", "Options (2–6)")).child(options))
            .child(
                section_card("timer", tx!("chat_timing", "Timing"))
                    .child(section(tx!("chat_voting_time", "Voting time")).child(
                        self.duration_chips(
                            "poll-dur",
                            POLL_DURATIONS,
                            self.poll_duration,
                            |p, v| p.poll_duration = v,
                            cx,
                        ),
                    ))
                    .child(section(tx!("chat_show_results", "Show results for")).child(
                        self.duration_chips(
                            "poll-show",
                            POLL_DISPLAY,
                            self.poll_display,
                            |p, v| p.poll_display = v,
                            cx,
                        ),
                    )),
            )
            .child(
                div().flex().child(
                    widgets::primary_button_icon(
                        "poll-create",
                        Some("vote"),
                        tx!("chat_start_poll", "Start poll"),
                    )
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.create_poll(cx))),
                ),
            )
            .into_any_element()
    }

    fn create_poll(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let title = self.forms.poll_title.read(cx).value().trim().to_string();
        let options: Vec<String> = self
            .forms
            .poll_options
            .iter()
            .map(|f| f.read(cx).value().trim().to_string())
            .filter(|o| !o.is_empty())
            .collect();
        if title.is_empty() || options.len() < 2 {
            self.flash(
                tx!(
                    "chat_poll_need",
                    "A question and at least two options, please"
                ),
                true,
            );
            cx.notify();
            return;
        }
        let (duration, display) = (self.poll_duration, self.poll_display);
        self.act(
            async move {
                rt::api()
                    .create_poll(&slug, &title, &options, duration, display)
                    .await
            },
            |panel, result, _| match result {
                Ok(()) => {
                    panel.flash(tx!("chat_poll_started", "Poll started"), false);
                    panel.sheet = None;
                    let fields: Vec<_> = std::iter::once(panel.forms.poll_title.clone())
                        .chain(panel.forms.poll_options.iter().cloned())
                        .collect();
                    for f in fields {
                        panel.set_input(&f, "");
                    }
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    pub(super) fn create_prediction_sheet(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.can_moderate() {
            return empty_state(
                "lock",
                tx!(
                    "chat_prediction_mods_only",
                    "Only moderators can start predictions."
                ),
            );
        }
        let presets: [(SharedString, SharedString); 4] = [
            (tx!("chat_preset_yes", "Yes"), tx!("chat_preset_no", "No")),
            (
                tx!("chat_preset_win", "Win"),
                tx!("chat_preset_lose", "Lose"),
            ),
            (
                tx!("chat_preset_over", "Over"),
                tx!("chat_preset_under", "Under"),
            ),
            (
                tx!("chat_preset_believe", "Believe"),
                tx!("chat_preset_doubt", "Doubt"),
            ),
        ];
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        for (i, (a, b)) in presets.into_iter().enumerate() {
            chips = chips.child(
                widgets::chip(("pred-preset", i), format!("{a} / {b}"), false)
                    .h(px(28.))
                    .px(px(10.))
                    .text_xs()
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        let (fa, fb) = (panel.forms.pred_a.clone(), panel.forms.pred_b.clone());
                        panel.set_input(&fa, a.to_string());
                        panel.set_input(&fb, b.to_string());
                        cx.notify();
                    })),
            );
        }
        let recent = self.recent_predictions_card(cx);
        let outcome = |dot: u32, field| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .child(
                    div()
                        .size(px(10.))
                        .flex_none()
                        .rounded_full()
                        .bg(gpui::rgb(dot)),
                )
                .child(div().flex_1().min_w_0().child(input(field, 30.)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .children(recent)
            .child(
                section_card("trophy", tx!("chat_question", "Question"))
                    .child(input(&self.forms.pred_title, 32.)),
            )
            .child(
                section_card("swords", tx!("chat_outcomes", "Outcomes"))
                    .child(chips)
                    .child(outcome(LEFT, &self.forms.pred_a))
                    .child(outcome(RIGHT, &self.forms.pred_b)),
            )
            .child(
                section_card("timer", tx!("chat_voting_time", "Voting time")).child(
                    self.duration_chips(
                        "pred-dur",
                        PREDICTION_DURATIONS,
                        self.prediction_duration,
                        |p, v| p.prediction_duration = v,
                        cx,
                    ),
                ),
            )
            .child(
                div().flex().child(
                    widgets::primary_button_icon(
                        "pred-create",
                        Some("trophy"),
                        tx!("chat_start_prediction", "Start prediction"),
                    )
                    .on_click(
                        cx.listener(|panel, _: &ClickEvent, _, cx| panel.create_prediction(cx)),
                    ),
                ),
            )
            .into_any_element()
    }

    /// Fetches the channel's recent predictions (to start one again).
    pub(super) fn load_recent_predictions(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if !session::signed_in() {
            return;
        }
        self.extras.recent_predictions = Load::Loading;
        self.act(
            async move { rt::api().recent_predictions(&slug).await },
            |panel, result, _| panel.extras.recent_predictions = super::sheets::load_state(result),
            cx,
        );
    }

    /// The recent predictions (one of each); a click fills the form with one.
    fn recent_predictions_card(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if matches!(self.extras.recent_predictions, Load::Idle) {
            self.load_recent_predictions(cx);
        }
        let list = match &self.extras.recent_predictions {
            Load::Ready(list) => list.clone(),
            Load::Loading => {
                return Some(
                    section_card(
                        "history",
                        tx!("prediction_presets_label", "Presets (History)"),
                    )
                    .child(super::sheets::loading_rows("recent-pred", 2)),
                );
            }
            _ => return None,
        };
        let mut seen = std::collections::HashSet::new();
        let unique: Vec<Prediction> = list
            .into_iter()
            .filter(|p| !p.title.trim().is_empty())
            .filter(|p| {
                seen.insert(format!(
                    "{}|{}",
                    p.title,
                    p.outcomes
                        .iter()
                        .map(|o| o.title.as_str())
                        .collect::<Vec<_>>()
                        .join("|")
                ))
            })
            .take(12)
            .collect();
        if unique.is_empty() {
            return None;
        }
        let mut rows = div()
            .id("recent-pred-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(220.))
            .overflow_y_scroll();
        for (i, p) in unique.into_iter().enumerate() {
            let outcomes = p
                .outcomes
                .iter()
                .map(|o| o.title.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            rows = rows.child(
                div()
                    .id(("recent-pred", i))
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .px(px(theme::S2))
                    .py(px(6.))
                    .rounded(px(theme::R_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(p.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .truncate()
                                    .child(outcomes),
                            ),
                    )
                    .when(p.duration > 0, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .font_family(theme::FONT_MONO)
                                .text_color(theme::dim())
                                .child(span(p.duration)),
                        )
                    })
                    .child(ui::icon("arrow-up-right", 13.).text_color(theme::dim()))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        let (ft, fa, fb) = (
                            panel.forms.pred_title.clone(),
                            panel.forms.pred_a.clone(),
                            panel.forms.pred_b.clone(),
                        );
                        panel.set_input(&ft, p.title.clone());
                        if let Some(o) = p.outcomes.first() {
                            panel.set_input(&fa, o.title.clone());
                        }
                        if let Some(o) = p.outcomes.get(1) {
                            panel.set_input(&fb, o.title.clone());
                        }
                        if PREDICTION_DURATIONS.contains(&p.duration) {
                            panel.prediction_duration = p.duration;
                        }
                        cx.notify();
                    })),
            );
        }
        Some(
            section_card(
                "history",
                tx!("prediction_presets_label", "Presets (History)"),
            )
            .child(rows),
        )
    }

    fn create_prediction(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let title = self.forms.pred_title.read(cx).value().trim().to_string();
        let outcomes: Vec<String> = [&self.forms.pred_a, &self.forms.pred_b]
            .iter()
            .map(|f| f.read(cx).value().trim().to_string())
            .collect();
        if title.is_empty() || outcomes.iter().any(|o| o.is_empty()) {
            self.flash(
                tx!(
                    "chat_prediction_need",
                    "A question and both outcomes, please"
                ),
                true,
            );
            cx.notify();
            return;
        }
        let duration = self.prediction_duration;
        self.act(
            async move {
                rt::api()
                    .create_prediction(&slug, &title, &outcomes, duration)
                    .await
            },
            |panel, result, cx| match result {
                Ok(()) => {
                    panel.flash(tx!("chat_prediction_started", "Prediction started"), false);
                    panel.close_sheet(cx);
                    for f in [
                        panel.forms.pred_title.clone(),
                        panel.forms.pred_a.clone(),
                        panel.forms.pred_b.clone(),
                    ] {
                        panel.set_input(&f, "");
                    }
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn duration_chips(
        &self,
        id: &'static str,
        options: &'static [i64],
        current: i64,
        set: fn(&mut ChatPanel, i64),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut row = div().flex().flex_wrap().gap(px(6.));
        for (i, value) in options.iter().enumerate() {
            let value = *value;
            row = row.child(
                widgets::chip((id, i), span(value), current == value)
                    .h(px(28.))
                    .px(px(10.))
                    .text_xs()
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        set(panel, value);
                        cx.notify();
                    })),
            );
        }
        row
    }
}

/// The prediction's status pill, whether bets are still taken, and the seconds left.
fn prediction_status(p: &Prediction) -> (gpui::Div, bool, Option<i64>) {
    let state = p.state.to_uppercase();
    let left_secs = p.closes_at_ms().map(|t| (t - now_ms()) / 1000);
    let active = p.is_active() && left_secs.is_none_or(|s| s > 0);
    let status = match state.as_str() {
        "ACTIVE" if active => status_pill(
            "timer",
            left_secs
                .map(countdown)
                .unwrap_or_else(|| tx!("chat_open", "Open")),
            true,
        ),
        "ACTIVE" | "LOCKED" => status_pill("lock", tx!("chat_locked", "Locked"), false),
        "RESOLVED" => status_pill("trophy", tx!("chat_resolved", "Resolved"), false),
        "CANCELLED" => status_pill("circle-x", tx!("chat_cancelled", "Cancelled"), false),
        other => status_pill("info", SharedString::from(other.to_string()), false),
    };
    (status, active, left_secs)
}

/// How the points are divided: blue against pink.
fn split_bar(p: &Prediction) -> gpui::Div {
    let total = p.total().max(0);
    let left_share = if total > 0 {
        p.outcomes[0].total_vote_amount as f32 / total as f32
    } else {
        0.5
    };
    div()
        .flex()
        .h(px(6.))
        .w_full()
        .gap(px(2.))
        .child(
            div()
                .h_full()
                .w(relative(left_share))
                .rounded_full()
                .bg(gpui::rgb(LEFT)),
        )
        .child(div().h_full().flex_1().rounded_full().bg(gpui::rgb(RIGHT)))
}

/// The two sides in a line under the bar: name and share, the left one at the left.
fn compact_sides(p: &Prediction, vote: Option<&PredictionVote>) -> gpui::Div {
    let total = p.total().max(0);
    let mut row = div().flex().items_center().gap(px(theme::S3));
    for (i, o) in p.outcomes.iter().take(2).enumerate() {
        let tint: gpui::Hsla = gpui::rgb(if i == 0 { LEFT } else { RIGHT }).into();
        let share = if total > 0 {
            o.total_vote_amount as f32 / total as f32 * 100.
        } else {
            0.
        };
        let won = p.winning_outcome_id.as_deref() == Some(o.id.as_str());
        let mine = vote.and_then(|v| v.outcome_id.as_deref()) == Some(o.id.as_str());
        let mark = if won {
            Some("trophy")
        } else if mine {
            Some("circle-check")
        } else {
            None
        };
        let name = div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::BOLD)
            .text_color(tint)
            .child(o.title.clone());
        let percent = div()
            .flex_none()
            .font_weight(FontWeight::BOLD)
            .child(format!("{share:.0}%"));
        let mut side = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .flex_1()
            .min_w_0()
            .text_xs();
        side = if i == 0 {
            side.children(mark.map(|m| ui::icon(m, 11.).text_color(tint)))
                .child(name)
                .child(percent)
        } else {
            side.justify_end()
                .child(percent)
                .child(name)
                .children(mark.map(|m| ui::icon(m, 11.).text_color(tint)))
        };
        row = row.child(side);
    }
    row
}

/// "You bet N on X", when you did.
fn you_bet(p: &Prediction, vote: Option<&PredictionVote>) -> Option<gpui::Div> {
    let v = vote?;
    let on = p
        .outcomes
        .iter()
        .find(|o| Some(o.id.as_str()) == v.outcome_id.as_deref())
        .map(|o| o.title.clone())?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_xs()
            .text_color(theme::accent())
            .child(ui::icon("circle-check", 12.).text_color(theme::accent()))
            .child(txf!(
                "chat_you_bet",
                "You bet %1$s on %2$s",
                format_number_grouped(v.total_vote_amount),
                on
            )),
    )
}

fn short(title: &str) -> String {
    let t: String = title.chars().take(12).collect();
    if title.chars().count() > 12 {
        format!("{t}…")
    } else {
        t
    }
}
