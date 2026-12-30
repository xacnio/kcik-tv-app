//! Channel points (balance, rewards to redeem, the mods' redemption queue) and Kicks (balance,
//! the gift shop, the pinned gifts strip).

use super::sheets::{
    action_icon, empty_state, failed, input, load_state, loading_rows, section_card,
};
use super::{ChatPanel, Load, Sheet};
use crate::{ui::images, system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::Corner;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, img, prelude::*, px, relative,
};
use gpui_component::Selectable;
use gpui_component::popover::Popover;
use gpui_component::switch::Switch;
use kciktv_core::api_chat::{Gift, GiftEvent, Prediction, Reward, RewardRedeemed};
use kciktv_core::format::{format_number_grouped, now_ms, parse_iso_millis};

/// The Kicks colour.
const KICKS: u32 = 0x00e5ff;

fn hex_color(c: Option<&str>) -> gpui::Hsla {
    c.and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .map(|v| gpui::rgb(v).into())
        .unwrap_or_else(|| theme::accent().into())
}

/// A big balance line: icon, amount, caption.
fn balance(icon: &str, tint: gpui::Rgba, amount: i64, caption: SharedString) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(widgets::icon_tile(icon, 38., tint))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(format_number_grouped(amount)),
                )
                .child(div().text_xs().text_color(theme::muted()).child(caption)),
        )
}

/// A cost tag: icon and number.
fn cost(icon: &str, tint: gpui::Rgba, amount: i64) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .h(px(22.))
        .rounded_full()
        .bg(gpui::Rgba { a: 0.14, ..tint })
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tint)
        .child(ui::glyph(icon, 12., tint))
        .child(format_number_grouped(amount))
}

/// The Kicks stage's height (the gift's picture, or the heap of coins).
const KICKS_STAGE_H: f32 = 150.;

/// How full the heap of coins is for a gift of `amount` Kicks (none under a thousand: the gift's picture shows).
fn pile_fill(amount: i64) -> Option<f32> {
    if amount < 1000 {
        return None;
    }
    let (lo, hi) = (1000f32.ln(), 50_000f32.ln());
    Some(0.25 + 0.75 * (((amount as f32).ln() - lo) / (hi - lo)).clamp(0., 1.))
}

/// What the mouse did on the Kicks slider: pressed at a stop, dragged to one, let go.
enum Slide {
    Down(usize),
    Drag(usize),
    Up,
}

/// Kick's stepped slider: `stops` dots, filled up to `index`; a press follows the mouse (nearest stop) until release.
fn tier_slider(
    stops: usize,
    index: usize,
    dragging: bool,
    on: std::rc::Rc<dyn Fn(Slide, &mut gpui::App)>,
) -> gpui::Div {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    const THUMB: f32 = 18.;
    let last = stops.saturating_sub(1).max(1) as f32;
    let at = index as f32 / last;
    let green = theme::accent();
    let mut track = div()
        .relative()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(theme::ink(0.12))
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .rounded_full()
                .w(relative(at))
                .bg(green),
        );
    for k in 1..stops.saturating_sub(1) {
        let f = k as f32 / last;
        track = track.child(
            div()
                .absolute()
                .top(px(1.))
                .left(relative(f))
                .ml(px(-2.))
                .size(px(4.))
                .rounded_full()
                .bg(if f <= at {
                    theme::alpha(0x000000, 0.35)
                } else {
                    theme::ink(0.4)
                }),
        );
    }
    let nearest = move |bounds: Bounds<gpui::Pixels>, x: gpui::Pixels| -> usize {
        let w = f32::from(bounds.size.width).max(1.);
        let f = ((f32::from(x) - f32::from(bounds.origin.x)) / w).clamp(0., 1.);
        (f * last).round() as usize
    };
    track = track
        .child(
            div()
                .absolute()
                .top(px(3. - THUMB / 2.))
                .left(relative(at))
                .ml(px(-THUMB / 2.))
                .size(px(THUMB))
                .rounded_full()
                .bg(green)
                .border_2()
                .border_color(gpui::white()),
        )
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |area, _, window, _| {
                    // The track itself (the area reaches past it, for an easier press).
                    let bounds = area.extend(gpui::Edges::all(px(-THUMB / 2.)));
                    let down = on.clone();
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                        if phase.bubble()
                            && e.button == MouseButton::Left
                            && area.contains(&e.position)
                        {
                            cx.stop_propagation();
                            down(Slide::Down(nearest(bounds, e.position.x)), cx);
                        }
                    });
                    if dragging {
                        let moved = on.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase.bubble() {
                                if e.pressed_button == Some(MouseButton::Left) {
                                    moved(Slide::Drag(nearest(bounds, e.position.x)), cx);
                                } else {
                                    moved(Slide::Up, cx);
                                }
                            }
                        });
                        let up = on.clone();
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                            if phase.capture() && e.button == MouseButton::Left {
                                up(Slide::Up, cx);
                            }
                        });
                    }
                },
            )
            .absolute()
            .top(px(-THUMB / 2.))
            .bottom(px(-THUMB / 2.))
            .left(px(-THUMB / 2.))
            .right(px(-THUMB / 2.)),
        );
    div()
        .w_full()
        .h(px(THUMB + 6.))
        .px(px(THUMB / 2.))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(track)
}

impl ChatPanel {
    pub(super) fn refresh_points(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if !session::signed_in() {
            return;
        }
        self.act(
            async move { rt::api().channel_points(&slug).await },
            |panel, result, _| match result {
                Ok(points) => panel.points = Some(points),
                Err(e) => log::warn!("channel points: {e}"),
            },
            cx,
        );
    }

    pub(super) fn refresh_kicks(&mut self, cx: &mut Context<Self>) {
        if !session::signed_in() {
            return;
        }
        self.act(
            async move { rt::api().kicks_balance().await },
            |panel, result, _| match result {
                Ok(kicks) => panel.kicks = Some(kicks),
                Err(e) => log::warn!("kicks balance: {e}"),
            },
            cx,
        );
    }

    pub(super) fn load_rewards(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.rewards = Load::Loading;
        self.reward_pick = None;
        self.refresh_points(cx);
        let s = slug.clone();
        self.act(
            async move { rt::api().rewards(&s).await },
            |panel, result, _| panel.rewards = load_state(result),
            cx,
        );
        if !matches!(self.extras.latest_prediction, Load::Ready(_)) {
            self.extras.latest_prediction = Load::Loading;
        }
        self.act(
            async move { rt::api().latest_prediction(&slug).await },
            |panel, result, _| {
                panel.extras.latest_prediction = match result {
                    Ok(event) => Load::Ready(event.and_then(|e| e.prediction)),
                    Err(e) => Load::Failed(e),
                }
            },
            cx,
        );
    }

    fn redeem(&mut self, reward: Reward, message: Option<String>, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if reward.is_user_input_required && message.as_deref().is_none_or(|m| m.trim().is_empty()) {
            self.flash(
                tx!("chat_reward_needs_message", "This reward needs a message"),
                true,
            );
            return;
        }
        let id = reward.id.clone();
        self.busy = true;
        self.act(
            async move {
                rt::api()
                    .redeem_reward(&slug, &id, message.as_deref())
                    .await
            },
            move |panel, result, _| {
                panel.busy = false;
                match result {
                    Ok(()) => {
                        if let Some(points) = &mut panel.points {
                            *points -= reward.cost;
                        }
                        panel.reward_pick = None;
                        let field = panel.forms.reward_msg.clone();
                        panel.set_input(&field, "");
                        panel.flash(txf!("chat_redeemed", "Redeemed %s", reward.title), false);
                    }
                    Err(e) => panel.flash(e, true),
                }
            },
            cx,
        );
    }

    /// The queue from its first page (keeping the reward it is filtered to), the rewards and the counts.
    pub(super) fn load_queue(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.extras.queue.reset_pages();
        self.load_queue_page(cx);
        if !matches!(self.manage_rewards, Load::Ready(_)) {
            self.manage_rewards = Load::Loading;
        }
        self.act(
            async move { rt::api().manage_rewards(&slug).await },
            |panel, result, _| panel.manage_rewards = load_state(result),
            cx,
        );
        self.load_queue_counts(cx);
    }

    /// Pending redemptions per reward (the queue's chips and menu badge); the rewards' names too, the first time.
    pub(super) fn load_queue_counts(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if !session::signed_in() {
            return;
        }
        if matches!(self.manage_rewards, Load::Idle) {
            let s = slug.clone();
            self.manage_rewards = Load::Loading;
            self.act(
                async move { rt::api().manage_rewards(&s).await },
                |panel, result, _| panel.manage_rewards = load_state(result),
                cx,
            );
        }
        self.act(
            async move { rt::api().redemption_counts(&slug).await },
            |panel, result, _| match result {
                Ok(counts) => {
                    let q = &mut panel.extras.queue;
                    q.total = Some(counts.iter().map(|(_, n)| n.max(&0)).sum());
                    q.counts = counts.into_iter().collect();
                }
                Err(e) => log::warn!("redemption counts: {e}"),
            },
            cx,
        );
    }

    /// The queue's current page.
    fn load_queue_page(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let q = &mut self.extras.queue;
        q.ticket += 1;
        let ticket = q.ticket;
        let token = q.tokens.get(q.page).cloned().flatten();
        let filter = q.filter.clone();
        self.queue = Load::Loading;
        let used = token.clone();
        self.act(
            async move {
                rt::api()
                    .redemptions_page(&slug, filter.as_deref(), token.as_deref())
                    .await
            },
            move |panel, result, _| {
                if panel.extras.queue.ticket != ticket {
                    return;
                }
                match result {
                    Ok((items, next)) => {
                        let q = &mut panel.extras.queue;
                        if q.tokens.is_empty() {
                            q.tokens.push(used);
                        }
                        q.next = next;
                        if q.page_size == 0 && !items.is_empty() {
                            q.page_size = items.len();
                        }
                        panel
                            .queue_selected
                            .retain(|id| items.iter().any(|r| &r.id == id));
                        panel.queue = Load::Ready(items);
                    }
                    Err(e) => panel.queue = Load::Failed(e),
                }
            },
            cx,
        );
    }

    /// Shows the queue of one reward (or all).
    fn filter_queue(&mut self, reward: Option<String>, cx: &mut Context<Self>) {
        if self.extras.queue.filter == reward {
            return;
        }
        self.extras.queue.filter = reward;
        self.extras.queue.reset_pages();
        self.queue_selected.clear();
        self.load_queue_page(cx);
        cx.notify();
    }

    /// The next or previous page of the queue.
    fn queue_turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        let q = &mut self.extras.queue;
        if forward {
            let Some(next) = q.next.clone() else { return };
            if q.page + 1 >= q.tokens.len() {
                q.tokens.truncate(q.page + 1);
                q.tokens.push(Some(next));
            }
            q.page += 1;
        } else {
            if q.page == 0 {
                return;
            }
            q.page -= 1;
        }
        self.queue_selected.clear();
        self.load_queue_page(cx);
        cx.notify();
    }

    /// A reward was redeemed in chat: one more waiting in the queue (unless it skips the queue).
    pub(super) fn on_reward_redeemed(&mut self, r: &RewardRedeemed, cx: &mut Context<Self>) {
        if !self.can_moderate() {
            return;
        }
        let reward = match &self.manage_rewards {
            Load::Ready(rewards) => rewards.iter().find(|w| w.title == r.reward_title).cloned(),
            _ => None,
        };
        if reward.as_ref().is_some_and(|w| w.skips_queue) {
            return;
        }
        if self.extras.queue.total.is_none() {
            self.load_queue_counts(cx);
            return;
        }
        let q = &mut self.extras.queue;
        if let Some(total) = q.total.as_mut() {
            *total += 1;
        }
        if let Some(w) = reward {
            *q.counts.entry(w.id).or_insert(0) += 1;
        }
        // The queue in sight: its first page shows the new one.
        if self.sheet == Some(Sheet::Queue) && self.extras.queue.page == 0 {
            self.load_queue_page(cx);
        }
    }

    /// Pending redemptions of the reward the queue shows (all without a filter).
    fn queue_count(&self, reward: Option<&str>) -> i64 {
        let q = &self.extras.queue;
        match reward {
            None => q.total.unwrap_or(0),
            Some(id) => q.counts.get(id).copied().unwrap_or(0),
        }
        .max(0)
    }

    fn resolve(&mut self, ids: Vec<String>, accept: bool, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        // At once in the counts (they're fetched again after).
        if let Load::Ready(items) = &self.queue {
            let q = &mut self.extras.queue;
            for r in items.iter().filter(|r| ids.contains(&r.id)) {
                if let Some(total) = q.total.as_mut() {
                    *total = (*total - 1).max(0);
                }
                if let Some(c) = q.counts.get_mut(&r.reward_id) {
                    *c = (*c - 1).max(0);
                }
            }
        }
        self.act(
            async move { rt::api().resolve_redemptions(&slug, &ids, accept).await },
            move |panel, result, cx| match result {
                Ok(()) => {
                    let text = if accept {
                        txf!("chat_redemptions_accepted", "Accepted %d redemptions", n)
                    } else {
                        txf!("chat_redemptions_rejected", "Rejected %d redemptions", n)
                    };
                    panel.flash(text, false);
                    panel.queue_selected.clear();
                    panel.load_queue_page(cx);
                    panel.load_queue_counts(cx);
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn pause_reward(&mut self, id: String, paused: bool, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.act(
            async move { rt::api().pause_reward(&slug, &id, paused).await },
            move |panel, result, cx| match result {
                Ok(()) => {
                    panel.flash(
                        if paused {
                            tx!("chat_reward_paused", "Reward paused")
                        } else {
                            tx!("chat_reward_resumed", "Reward resumed")
                        },
                        false,
                    );
                    panel.load_queue(cx);
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    pub(super) fn load_gifts(&mut self, cx: &mut Context<Self>) {
        self.gift_pick = None;
        self.refresh_kicks(cx);
        if matches!(self.gifts, Load::Ready(_)) {
            return;
        }
        self.gifts = Load::Loading;
        self.act(
            async move { rt::api().gifts().await },
            |panel, result, _| panel.gifts = load_state(result),
            cx,
        );
    }

    fn send_gift(&mut self, gift: Gift, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else {
            return;
        };
        let message = self.forms.gift_msg.read(cx).value().trim().to_string();
        if self.kicks.is_some_and(|k| k < gift.amount) {
            self.flash(tx!("chat_not_enough_kicks", "Not enough Kicks"), true);
            cx.notify();
            return;
        }
        let id = gift.gift_id.clone();
        self.busy = true;
        self.act(
            async move { rt::api().send_gift(channel_id, &id, &message).await },
            move |panel, result, cx| {
                panel.busy = false;
                match result {
                    Ok(balance) => {
                        panel.kicks = balance.or(panel.kicks.map(|k| k - gift.amount));
                        let field = panel.forms.gift_msg.clone();
                        panel.set_input(&field, "");
                        panel.flash(txf!("chat_gift_sent", "Sent %s", gift.name), false);
                        if balance.is_none() {
                            panel.refresh_kicks(cx);
                        }
                    }
                    Err(e) => panel.flash(e, true),
                }
            },
            cx,
        );
    }

    /// Gifts pinned above the chat until they expire.
    pub(super) fn gift_strip(&mut self) -> Option<gpui::Stateful<gpui::Div>> {
        let now = now_ms();
        self.pinned_gifts.retain(|g| {
            g.expires_at
                .as_deref()
                .and_then(parse_iso_millis)
                .is_none_or(|t| t > now)
        });
        if self.pinned_gifts.is_empty() {
            return None;
        }
        // Its own row over the chat, set off by a hairline: the messages scroll away under it, not against
        // the pills.
        let mut strip = div()
            .id("gift-strip")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(theme::S2))
            .py(px(7.))
            .border_b_1()
            .border_color(theme::edge())
            .overflow_x_scroll();
        for (i, g) in self.pinned_gifts.clone().into_iter().enumerate() {
            // A click opens the gift's card over the chat (a popup, not a line in it).
            let card = g.clone();
            strip = strip.child(
                Popover::new(("pinned-gift-pop", i))
                    .appearance(false)
                    .anchor(Corner::TopLeft)
                    .trigger(GiftPill {
                        index: i,
                        gift: g,
                        open: false,
                    })
                    .content(move |_, _, cx| gift_card(&card, cx)),
            );
        }
        Some(strip)
    }

    pub(super) fn rewards_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            return empty_state(
                "lock",
                tx!("chat_points_sign_in", "Sign in to use channel points."),
            );
        }
        let points = self.points.unwrap_or(0);
        let col = div().flex().flex_col().gap(px(theme::S3)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .p(px(theme::S3))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .child(balance(
                    "points",
                    theme::accent(),
                    points,
                    tx!("chat_your_points", "Your channel points"),
                ))
                .when(self.can_moderate(), |d| {
                    d.child(
                        action_icon(
                            "open-queue",
                            "inbox",
                            tx!("chat_reward_queue", "Reward queue"),
                        )
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, _, cx| panel.open_sheet(Sheet::Queue, cx),
                        )),
                    )
                }),
        );
        if let Some(reward) = self.reward_pick.clone() {
            let prompt: SharedString = reward
                .prompt
                .clone()
                .filter(|p| !p.is_empty())
                .map(SharedString::from)
                .unwrap_or_else(|| tx!("chat_your_message", "Your message"));
            let r = reward.clone();
            return col
                .child(
                    section_card("gift", tx!("chat_redeem", "Redeem"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(theme::S2))
                                .child(
                                    div()
                                        .w(px(4.))
                                        .h(px(28.))
                                        .rounded(px(2.))
                                        .bg(hex_color(reward.background_color.as_deref())),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(reward.title.clone()),
                                )
                                .child(cost("points", theme::accent(), reward.cost)),
                        )
                        .child(div().text_xs().text_color(theme::muted()).child(prompt))
                        .child(input(&self.forms.reward_msg, 32.))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .child(if self.busy {
                                    widgets::busy_button(
                                        "redeem-busy",
                                        tx!("chat_redeem", "Redeem"),
                                    )
                                } else {
                                    widgets::primary_button_icon(
                                        "redeem-go",
                                        Some("gift"),
                                        tx!("chat_redeem", "Redeem"),
                                    )
                                    .on_click(cx.listener(
                                        move |panel, _: &ClickEvent, _, cx| {
                                            let msg =
                                                panel.forms.reward_msg.read(cx).value().to_string();
                                            panel.redeem(r.clone(), Some(msg), cx);
                                        },
                                    ))
                                })
                                .child(
                                    widgets::ghost_button(
                                        "redeem-cancel",
                                        Some("arrow-left"),
                                        tx!("chat_back", "Back"),
                                    )
                                    .on_click(cx.listener(
                                        |panel, _: &ClickEvent, _, cx| {
                                            panel.reward_pick = None;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .into_any_element();
        }
        let col = col.children(self.latest_prediction_card(cx));
        let rewards = match &self.rewards {
            Load::Ready(r) => r.clone(),
            Load::Failed(e) => return col.child(failed(e.clone())).into_any_element(),
            _ => {
                return col
                    .child(loading_rows("rewards-load", 5))
                    .into_any_element();
            }
        };
        if rewards.is_empty() {
            return col
                .child(empty_state(
                    "gift",
                    tx!("chat_no_rewards", "This channel has no rewards."),
                ))
                .into_any_element();
        }
        let mut list = div().flex().flex_col().gap(px(6.));
        for (i, reward) in rewards.into_iter().enumerate() {
            let usable = reward.is_enabled && !reward.is_paused && reward.cost <= points;
            let color = hex_color(reward.background_color.as_deref());
            let r = reward.clone();
            let mut item = div()
                .id(("reward", i))
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(theme::S2))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .when(!usable, |d| d.opacity(0.5))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(20.))
                        .child(ui::icon("gift", 17.).text_color(color)),
                )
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
                                .child(reward.title.clone()),
                        )
                        .children(
                            reward
                                .description
                                .clone()
                                .filter(|d| !d.is_empty())
                                .map(|d| {
                                    div()
                                        .text_xs()
                                        .text_color(theme::muted())
                                        .line_clamp(2)
                                        .text_ellipsis()
                                        .child(d)
                                }),
                        )
                        .when(reward.is_paused, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .text_xs()
                                    .text_color(theme::warning())
                                    .child(ui::icon("pause", 10.).text_color(theme::warning()))
                                    .child(tx!("chat_paused_reward", "Paused")),
                            )
                        })
                        .when(reward.is_user_input_required, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .text_xs()
                                    .text_color(theme::dim())
                                    .child(ui::icon("message-square", 10.).text_color(theme::dim()))
                                    .child(tx!("chat_needs_message", "Needs a message")),
                            )
                        }),
                )
                .child(cost("points", theme::accent(), reward.cost));
            if usable {
                item = item
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()).border_color(theme::edge_strong()))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        if r.is_user_input_required {
                            panel.reward_pick = Some(r.clone());
                            cx.notify();
                        } else {
                            panel.redeem(r.clone(), None, cx);
                        }
                    }));
            }
            list = list.child(item);
        }
        col.child(list).into_any_element()
    }

    pub(super) fn queue_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.can_moderate() {
            return empty_state(
                "lock",
                tx!("chat_queue_mods_only", "Only moderators can see the queue."),
            );
        }
        let mut col = div().flex().flex_col().gap(px(theme::S3));
        // The reward whose queue shows, picked from a menu with what waits for each.
        let filter = self.extras.queue.filter.clone();
        let mut current: Option<Reward> = None;
        let mut entries: Vec<(Option<String>, String, i64, bool)> = vec![(
            None,
            tx!("reward_queue_all", "All rewards").to_string(),
            self.queue_count(None),
            false,
        )];
        if let Load::Ready(rewards) = &self.manage_rewards {
            for r in rewards.iter().filter(|r| r.is_enabled) {
                if filter.as_deref() == Some(r.id.as_str()) {
                    current = Some(r.clone());
                }
                entries.push((
                    Some(r.id.clone()),
                    r.title.clone(),
                    self.queue_count(Some(&r.id)),
                    r.is_paused,
                ));
            }
        }
        let label = entries
            .iter()
            .find(|(id, ..)| *id == filter)
            .map(|(_, name, count, _)| format!("{name} · {count}"))
            .unwrap_or_else(|| tx!("reward_queue_all", "All rewards").to_string());
        let panel = cx.weak_entity();
        let chosen = filter.clone();
        col = col.child(div().flex().child(super::sheets::picker(
            "q-filter",
            Some("inbox"),
            label,
            move |mut menu, _, _| {
                for (id, name, count, paused) in entries.clone() {
                    let on = id == chosen;
                    let text = if paused {
                        format!("{name} · {count} · ⏸")
                    } else {
                        format!("{name} · {count}")
                    };
                    let panel = panel.clone();
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::new(text)
                            .checked(on)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                let _ = panel.update(cx, |p, cx| p.filter_queue(id, cx));
                            }),
                    );
                }
                menu
            },
        )));
        if let Some(r) = current {
            let id = r.id.clone();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .px(px(theme::S3))
                    .py(px(theme::S2))
                    .rounded(px(theme::R_MD))
                    .bg(theme::glass_fill())
                    .border_1()
                    .border_color(theme::edge())
                    .text_sm()
                    .child(ui::icon("pause", 14.).text_color(if r.is_paused {
                        theme::warning()
                    } else {
                        theme::muted()
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(tx!("reward_queue_pause_redemptions", "Pause Redemptions")),
                    )
                    .child(Switch::new("q-pause-filter").checked(r.is_paused).on_click(
                        cx.listener(move |panel, on: &bool, _, cx| {
                            panel.pause_reward(id.clone(), *on, cx)
                        }),
                    )),
            );
        }
        let mut pending = section_card("inbox", tx!("chat_pending", "Pending"));
        match &self.queue {
            Load::Ready(items) if items.is_empty() => {
                pending = pending
                    .child(empty_state(
                        "circle-check",
                        tx!("reward_queue_empty", "No pending requests"),
                    ))
                    .children(self.queue_pager(cx))
            }
            Load::Ready(items) => {
                let items = items.clone();
                let all: Vec<String> = items.iter().map(|r| r.id.clone()).collect();
                let selected: Vec<String> = self.queue_selected.iter().cloned().collect();
                let some = !selected.is_empty();
                let target = if some { selected } else { all };
                let (accept, reject) = (target.clone(), target);
                pending = pending.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            action_icon(
                                "q-accept-all",
                                "check",
                                if some {
                                    tx!("chat_accept_selected", "Accept selected")
                                } else {
                                    tx!("chat_accept_all", "Accept all")
                                },
                            )
                            .text_color(theme::accent())
                            .on_click(cx.listener(
                                move |panel, _: &ClickEvent, _, cx| {
                                    panel.resolve(accept.clone(), true, cx)
                                },
                            )),
                        )
                        .child(
                            action_icon(
                                "q-reject-all",
                                "x",
                                if some {
                                    tx!("chat_reject_selected", "Reject selected")
                                } else {
                                    tx!("chat_reject_all", "Reject all")
                                },
                            )
                            .text_color(theme::danger())
                            .on_click(cx.listener(
                                move |panel, _: &ClickEvent, _, cx| {
                                    panel.resolve(reject.clone(), false, cx)
                                },
                            )),
                        ),
                );
                for (i, r) in items.into_iter().enumerate() {
                    let on = self.queue_selected.contains(&r.id);
                    let (id_toggle, id_ok, id_no) = (r.id.clone(), r.id.clone(), r.id.clone());
                    let when = r
                        .created_at
                        .as_deref()
                        .map(crate::ui::cards::ago)
                        .unwrap_or_default();
                    pending = pending.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .p(px(theme::S2))
                            .rounded(px(theme::R_SM))
                            .bg(if on {
                                theme::accent_soft().into()
                            } else {
                                theme::hover()
                            })
                            .child(
                                div()
                                    .id(("q-check", i))
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(18.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if on {
                                        theme::accent().into()
                                    } else {
                                        theme::edge_strong()
                                    })
                                    .when(on, |d| {
                                        d.bg(theme::accent()).child(
                                            ui::icon("check", 12.).text_color(theme::on_accent()),
                                        )
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                                        if !panel.queue_selected.remove(&id_toggle) {
                                            panel.queue_selected.insert(id_toggle.clone());
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_sm()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(theme::name_color(
                                                        r.user_color.as_deref(),
                                                    ))
                                                    .child(r.username.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme::dim())
                                                    .child(when),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::muted())
                                            .child(r.reward_title.clone().unwrap_or_default()),
                                    )
                                    .children(r.user_input.clone().filter(|i| !i.is_empty()).map(
                                        |i| {
                                            div()
                                                .text_xs()
                                                .italic()
                                                .text_color(theme::text())
                                                .child(format!("“{i}”"))
                                        },
                                    )),
                            )
                            .child(
                                widgets::icon_button(
                                    ("q-ok", i),
                                    "check",
                                    tx!("chat_accept", "Accept"),
                                )
                                .size(px(28.))
                                .on_click(cx.listener(
                                    move |panel, _: &ClickEvent, _, cx| {
                                        panel.resolve(vec![id_ok.clone()], true, cx)
                                    },
                                )),
                            )
                            .child(
                                widgets::icon_button(
                                    ("q-no", i),
                                    "x",
                                    tx!("chat_reject", "Reject"),
                                )
                                .size(px(28.))
                                .on_click(cx.listener(
                                    move |panel, _: &ClickEvent, _, cx| {
                                        panel.resolve(vec![id_no.clone()], false, cx)
                                    },
                                )),
                            ),
                    );
                }
                pending = pending.children(self.queue_pager(cx));
            }
            Load::Failed(e) => pending = pending.child(failed(e.clone())),
            _ => pending = pending.child(loading_rows("queue-load", 3)),
        }
        col = col.child(pending);
        let mut manage = section_card("points", tx!("chat_rewards", "Rewards"));
        match &self.manage_rewards {
            Load::Ready(rewards) => {
                for (i, r) in rewards.clone().into_iter().enumerate() {
                    let (id, paused) = (r.id.clone(), r.is_paused);
                    manage = manage.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .text_sm()
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(hex_color(r.background_color.as_deref())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(paused, |d| d.text_color(theme::muted()))
                                    .child(r.title.clone()),
                            )
                            .child(cost("points", theme::accent(), r.cost))
                            .child(
                                widgets::icon_button(
                                    ("q-pause", i),
                                    if paused { "play" } else { "pause" },
                                    if paused {
                                        tx!("chat_resume", "Resume")
                                    } else {
                                        tx!("chat_pause", "Pause")
                                    },
                                )
                                .size(px(28.))
                                .on_click(cx.listener(
                                    move |panel, _: &ClickEvent, _, cx| {
                                        panel.pause_reward(id.clone(), !paused, cx)
                                    },
                                )),
                            ),
                    );
                }
            }
            Load::Failed(e) => manage = manage.child(failed(e.clone())),
            _ => manage = manage.child(loading_rows("manage-load", 3)),
        }
        col.child(manage).into_any_element()
    }

    /// Previous / next page and "page / pages", when there is more than one page.
    fn queue_pager(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let q = &self.extras.queue;
        if q.page == 0 && q.next.is_none() {
            return None;
        }
        let count = self.queue_count(q.filter.as_deref()) as usize;
        let pages = if q.page_size > 0 {
            count.div_ceil(q.page_size)
        } else {
            q.page + 1
        }
        .max(q.page + 1 + q.next.is_some() as usize);
        let (back, more) = (q.page > 0, q.next.is_some());
        let arrow = |id: &'static str, icon: &str, tip: SharedString, on: bool| {
            widgets::icon_button(id, icon, tip)
                .size(px(28.))
                .when(!on, |d| d.opacity(0.35))
        };
        Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(theme::S2))
                .pt(px(4.))
                .child(
                    arrow(
                        "q-prev",
                        "chevron-left",
                        tx!("chat_previous", "Previous"),
                        back,
                    )
                    .when(back, |d| {
                        d.on_click(
                            cx.listener(|panel, _: &ClickEvent, _, cx| panel.queue_turn(false, cx)),
                        )
                    }),
                )
                .child(
                    div()
                        .min_w(px(56.))
                        .text_center()
                        .text_xs()
                        .font_family(theme::FONT_MONO)
                        .text_color(theme::muted())
                        .child(format!("{} / {}", q.page + 1, pages)),
                )
                .child(
                    arrow("q-next", "chevron-right", tx!("chat_next", "Next"), more).when(
                        more,
                        |d| {
                            d.on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.queue_turn(true, cx)
                            }))
                        },
                    ),
                ),
        )
    }

    /// The latest prediction on the points sheet; a click brings a running one up over the chat.
    fn latest_prediction_card(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let latest = match &self.extras.latest_prediction {
            Load::Ready(p) => p.clone(),
            _ => None,
        };
        // The live one is newer than the fetched one.
        let p: Prediction = self.prediction.clone().or(latest)?;
        let state = p.state.to_lowercase();
        let total = p.total();
        let winner = p
            .outcomes
            .iter()
            .find(|o| Some(o.id.as_str()) == p.winning_outcome_id.as_deref());
        let (icon, tint, title, status): (&str, gpui::Rgba, String, SharedString) =
            match state.as_str() {
                "resolved" => (
                    "trophy",
                    theme::accent(),
                    winner.map(|w| w.title.clone()).unwrap_or_else(|| {
                        tx!("prediction_resolved_title", "Resolved").to_string()
                    }),
                    format!(
                        "{}{}",
                        tx!("prediction_ended_desc", "Prediction ended / Distributed: "),
                        format_number_grouped(winner.map(|w| w.total_vote_amount).unwrap_or(total))
                    )
                    .into(),
                ),
                "cancelled" => (
                    "undo-2",
                    theme::muted(),
                    p.title.clone(),
                    format!(
                        "{} · {}",
                        tx!(
                            "prediction_cancelled_desc",
                            "prediction cancelled / points refunded"
                        ),
                        format_number_grouped(total)
                    )
                    .into(),
                ),
                "active" => (
                    "timer",
                    theme::accent(),
                    p.title.clone(),
                    tx!("prediction_active", "Active"),
                ),
                "locked" => (
                    "lock",
                    theme::warning(),
                    p.title.clone(),
                    tx!("prediction_status_locked", "Locked"),
                ),
                _ => return None,
            };
        let running = matches!(state.as_str(), "active" | "locked");
        let mut card = div()
            .id("latest-prediction")
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(theme::S3))
            .rounded(px(theme::R_MD))
            .bg(theme::glass_fill())
            .border_1()
            .border_color(theme::edge())
            .child(widgets::icon_tile(icon, 34., tint))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(widgets::caps_label(tx!(
                        "prediction_menu_title",
                        "Predictions"
                    )))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if running { tint } else { theme::muted() })
                            .child(status),
                    ),
            );
        // Running or over: a click shows it over the chat (an ended one with its result, for a while) and opens its
        // drawer in this one's place.
        card = card
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(ui::icon("chevron-right", 14.).text_color(theme::dim()))
            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                if panel.prediction.as_ref().is_none_or(|old| old.id != p.id) {
                    panel.apply_prediction(Some(p.clone()), None);
                }
                panel.show_live(super::live_strip::LiveTab::Prediction);
                panel.open_sheet(Sheet::Prediction, cx);
            }));
        Some(card)
    }

    pub(super) fn gifts_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !session::signed_in() {
            return empty_state("lock", tx!("chat_kicks_sign_in", "Sign in to send Kicks."));
        }
        let tint = gpui::rgb(KICKS);
        let kicks = self.kicks.unwrap_or(0);
        let col = div().flex().flex_col().gap(px(theme::S3)).child(
            div()
                .p(px(theme::S3))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .child(balance(
                    "kicks",
                    tint,
                    kicks,
                    tx!("chat_your_kicks", "Your Kicks"),
                )),
        );
        let gifts = match &self.gifts {
            Load::Ready(g) => {
                let mut g = g.clone();
                g.sort_by_key(|g| g.amount);
                g
            }
            Load::Failed(e) => return col.child(failed(e.clone())).into_any_element(),
            _ => {
                return col
                    .child(ui::skeleton(
                        "kicks-sk-stage",
                        relative(1.),
                        px(KICKS_STAGE_H),
                        theme::R_MD,
                    ))
                    .child(ui::skeleton("kicks-sk-bar", relative(1.), px(8.), 4.))
                    .into_any_element();
            }
        };
        if gifts.is_empty() {
            return col.into_any_element();
        }
        // Kick's slider: every gift a stop on it, smallest first (their amounts and message limits as they are).
        let index = self
            .gift_pick
            .as_ref()
            .and_then(|p| gifts.iter().position(|g| g.gift_id == p.gift_id))
            .unwrap_or(0);
        let gift = gifts[index].clone();
        let green = theme::accent();
        let mut stage = div()
            .relative()
            .w_full()
            .h(px(KICKS_STAGE_H))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden();
        stage = match pile_fill(gift.amount) {
            // Big gifts: the heap of coins (Kick's smallest gift is the coin).
            Some(fill) => {
                let pile = self
                    .kicks_pile
                    .get_or_insert_with(|| cx.new(|_| super::kicks_pile::KicksPile::new()))
                    .clone();
                let coin = gifts[0].image_url();
                pile.update(cx, |p, cx| p.set(&coin, fill, cx));
                stage.child(div().absolute().inset_0().child(pile))
            }
            None => stage.child(match images::get(&gift.image_url(), cx) {
                Some(i) => img(i).size(px(112.)).into_any_element(),
                None => ui::skeleton("gift-pick-img", px(96.), px(96.), 12.).into_any_element(),
            }),
        };
        let me = cx.entity().downgrade();
        let stops = std::rc::Rc::new(gifts.clone());
        let on_slide: std::rc::Rc<dyn Fn(Slide, &mut gpui::App)> =
            std::rc::Rc::new(move |slide, cx| {
                let stops = stops.clone();
                let _ = me.update(cx, |panel, cx| {
                    let at = match slide {
                        Slide::Down(i) => {
                            panel.gift_drag = true;
                            Some(i)
                        }
                        Slide::Drag(i) => Some(i),
                        Slide::Up => {
                            panel.gift_drag = false;
                            None
                        }
                    };
                    if let Some(g) = at.and_then(|i| stops.get(i)) {
                        if panel.gift_pick.as_ref().map(|p| &p.gift_id) != Some(&g.gift_id) {
                            panel.gift_pick = Some(g.clone());
                        }
                    }
                    cx.notify();
                });
            });
        let mut pick = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(div().text_sm().text_color(theme::muted()).child(tx!(
                "chat_kicks_slide_hint",
                "Slide to choose how many KICKs to send"
            )))
            .child(stage)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(green)
                            .child(format_number_grouped(gift.amount)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(gift.name.clone()),
                    ),
            )
            .child(tier_slider(gifts.len(), index, self.gift_drag, on_slide));
        let limit = gift.character_limit.filter(|l| *l > 0);
        let typed = self.forms.gift_msg.read(cx).value().chars().count() as i64;
        pick = pick.child(input(&self.forms.gift_msg, 32.));
        if let Some(limit) = limit {
            pick = pick.child(
                div()
                    .text_xs()
                    .text_color(if typed > limit {
                        theme::danger()
                    } else {
                        theme::muted()
                    })
                    .child(format!("{typed}/{limit}")),
            );
        }
        let short = self
            .kicks
            .map(|k| gift.amount - k)
            .filter(|missing| *missing > 0);
        if let Some(missing) = short {
            pick = pick
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .p(px(theme::S3))
                        .rounded(px(theme::R_MD))
                        .bg(theme::glass_fill())
                        .border_l_2()
                        .border_color(theme::edge_strong())
                        .text_sm()
                        .text_color(theme::muted())
                        .child(ui::icon("info", 16.).flex_none())
                        .child(txf!(
                            "chat_kicks_need_more",
                            "You need %s more KICKs to send this gift",
                            format_number_grouped(missing)
                        )),
                )
                .child(
                    div().flex().justify_center().child(
                        widgets::primary_button_icon(
                            "kicks-top-up",
                            Some("plus"),
                            tx!("chat_kicks_top_up_to_send", "Get Kicks to send"),
                        )
                        .on_click(cx.listener(
                            |panel, _: &ClickEvent, window, cx| panel.open_kicks_top_up(window, cx),
                        )),
                    ),
                );
        } else {
            let g = gift.clone();
            pick = pick.child(div().flex().justify_center().child(if self.busy {
                widgets::busy_button("gift-busy", tx!("chat_send", "Send"))
            } else {
                widgets::primary_button_icon("gift-send", Some("send"), tx!("chat_send", "Send"))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        let typed = panel.forms.gift_msg.read(cx).value().chars().count() as i64;
                        if limit.is_some_and(|l| typed > l) {
                            panel.flash(
                                tx!("chat_message_too_long", "The message is too long"),
                                true,
                            );
                            cx.notify();
                            return;
                        }
                        panel.send_gift(g.clone(), cx)
                    }))
            }));
        }
        col.child(pick).into_any_element()
    }

    /// Kick's own channel page in the app's browser window, signed in, with its Kicks panel open (buying stays on Kick).
    fn open_kicks_top_up(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let open = crate::system::webview::SiteOpen {
            title: format!("Kick · {}", tx!("chat_kicks_top_up", "Get Kicks")),
            url: crate::ui::cards::channel_url(&slug),
            near: Some(crate::player::media_controls::native_handle(window)).filter(|h| *h != 0),
            kick_token: session::raw_token(),
            click: Some(r#"[data-testid="gift-shop-button"]"#.to_string()),
        };
        if let Err(e) = crate::system::webview::open_site_with(open) {
            self.flash(e, true);
            cx.notify();
        }
    }
}

impl ChatPanel {
    /// A redeemed channel points reward: a dark card with a stripe in the reward's colour; who, what, their note and cost.
    pub(super) fn reward_card(
        &self,
        line: &super::ChatLine,
        reward: &kciktv_core::api_chat::RewardRedeemed,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let size = self.view.size;
        let color: gpui::Hsla = reward
            .reward_background_color
            .as_deref()
            .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
            .map(|c| gpui::rgb(c).into())
            .unwrap_or_else(|| theme::accent().into());

        let name = reward.username.clone();
        let header = format!("{} {}", name, crate::system::i18n::t("chat_reward_used"));
        let bold = gpui::HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: Some(gpui::rgb(0xffffff).into()),
            ..Default::default()
        };
        let slug = name.to_lowercase();
        let open = name.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ui::icon("gift", 18.).flex_none().text_color(color))
            .child(
                div()
                    .id(("reward-head", line.seq as usize))
                    .flex_1()
                    .min_w_0()
                    .text_size(px(size * 0.86))
                    .text_color(gpui::rgb(0xaaaaaa))
                    .cursor_pointer()
                    .child(gpui::StyledText::new(header).with_highlights([(0..name.len(), bold)]))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.open_user(&open, &slug, None, None, cx)
                    })),
            );
        let mut body = div().flex().flex_col().p(px(10.)).child(head).child(
            div()
                .mt(px(6.))
                .text_size(px(size))
                .line_height(px(size * 1.35))
                .font_weight(FontWeight::BOLD)
                .text_color(gpui::rgb(0xffffff))
                .child(SharedString::from(reward.reward_title.clone())),
        );
        if let Some(input) = reward.user_input.clone().filter(|i| !i.trim().is_empty()) {
            let mut text = div().flex().flex_wrap().gap_x(px(4.));
            for (k, word) in input.split_whitespace().enumerate() {
                text = if word.starts_with("https://") {
                    let url = word
                        .trim_end_matches(['.', ',', '!', '?', ')', ']', ';'])
                        .to_string();
                    text.child(
                        div()
                            .id(("reward-link", line.seq as usize * 64 + k))
                            .text_color(theme::accent())
                            .cursor_pointer()
                            .hover(|s| s.underline())
                            .child(SharedString::from(word.to_string()))
                            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                                panel.open_link(&url, cx)
                            })),
                    )
                } else {
                    text.child(SharedString::from(word.to_string()))
                };
            }
            body = body.child(
                div()
                    .mt(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(gpui::rgb(0x25282d))
                    .text_size(px(size))
                    .line_height(px(size * 1.4))
                    .text_color(gpui::rgb(0xdddddd))
                    .child(text),
            );
        }
        if let Some(cost) = reward.reward_cost.filter(|c| *c > 0) {
            body = body.child(
                div()
                    .mt(px(6.))
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(3.))
                    .text_size(px(size * 0.75))
                    .text_color(gpui::rgb(0xaaaaaa))
                    .child(
                        ui::icon("points", (size * 0.95).round()).text_color(gpui::rgb(0xaaaaaa)),
                    )
                    .child(SharedString::from(format!(
                        "-{}",
                        format_number_grouped(cost)
                    ))),
            );
        }
        div()
            .flex()
            .flex_col()
            .rounded(px(8.))
            .overflow_hidden()
            .bg(gpui::rgb(0x141517))
            .shadow(vec![gpui::BoxShadow {
                color: theme::alpha(0x000000, 0.35),
                offset: gpui::point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
            }])
            .child(div().h(px(3.)).w_full().bg(color))
            .child(body)
    }
}

/// Kicks from this many up get the big card: a wash in the sender's colour, a bigger picture, their message.
const BIG_KICKS: i64 = 500;

impl ChatPanel {
    /// Kicks sent in chat: who sent which gift, the message (big gifts), the amount and picture; big gifts on a colour wash.
    pub(super) fn kicks_card(
        &self,
        line: &super::ChatLine,
        event: &GiftEvent,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let size = self.view.size;
        let sender = event.sender.clone().unwrap_or_default();
        let gift = event.gift.clone().unwrap_or_default();
        let big = gift.amount >= BIG_KICKS;
        let color = theme::name_color(sender.username_color.as_deref());
        let picture_size = if big { 56. } else { 40. };

        let slug = sender.username.to_lowercase();
        let (name, name_color) = (sender.username.clone(), sender.username_color.clone());
        let gift_name = if gift.name.is_empty() {
            crate::system::i18n::t("gift").to_string()
        } else {
            gift.name.clone()
        };
        // One run of text (it wraps as a sentence): the name in its colour, then "sent <gift>". A click opens
        // the sender's card.
        let sent = crate::system::i18n::tf("gift_sent_label", &[&gift_name]);
        let header = format!("{} {sent}", sender.username);
        let name_end = sender.username.len();
        let head = div()
            .id(("kicks-head", line.seq as usize))
            .text_size(px(size))
            .line_height(px(size * 1.4))
            .font_weight(FontWeight::BOLD)
            .text_color(theme::text())
            .cursor_pointer()
            .child(gpui::StyledText::new(header).with_highlights([(
                0..name_end,
                gpui::HighlightStyle {
                    color: Some(color),
                    ..Default::default()
                },
            )]))
            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                panel.open_user(&name, &slug, name_color.clone(), None, cx)
            }));
        let mut text = div().flex().flex_col().flex_1().min_w_0().child(head);
        if big {
            if let Some(message) = event.message.clone().filter(|m| !m.trim().is_empty()) {
                text = text.child(
                    div()
                        .mt(px(6.))
                        .text_size(px(size))
                        .line_height(px(size * 1.45))
                        .text_color(theme::text())
                        .child(message),
                );
            }
        }
        text = text.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .mt(px(if big { 8. } else { 4. }))
                .text_size(px(size * 0.9))
                .font_weight(FontWeight::BOLD)
                .text_color(theme::text())
                .child(ui::kicks((size * 0.95).round()))
                .child(format_number_grouped(gift.amount)),
        );
        let picture = match images::get(&gift.image_url(), cx) {
            Some(image) => img(image)
                .size(px(picture_size))
                .flex_none()
                .into_any_element(),
            None => div().size(px(picture_size)).flex_none().into_any_element(),
        };
        let card = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(theme::R_SM))
            .overflow_hidden();
        let card = if big {
            card.px(px(10.)).py(px(10.)).bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(color.opacity(0.), 0.),
                gpui::linear_color_stop(color.opacity(0.39), 1.),
            ))
        } else {
            card.px(px(12.))
                .py(px(6.))
                .bg(gpui::rgb(0x0f0f0f))
                .border_1()
                .border_color(gpui::rgb(0x3a3a3a))
        };
        card.child(text)
            .child(picture)
            .when(self.view.timestamps, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .font_family(theme::FONT_MONO)
                        .text_color(theme::dim())
                        .child(line.time.clone()),
                )
            })
    }
}

/// A pinned gift in the strip: picture, sender, Kicks. Its card opens from it ([`gift_card`]).
#[derive(IntoElement)]
struct GiftPill {
    index: usize,
    gift: GiftEvent,
    open: bool,
}

impl Selectable for GiftPill {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for GiftPill {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let tint = gpui::rgb(KICKS);
        let sender = self.gift.sender.clone().unwrap_or_default();
        let gift = self.gift.gift.clone().unwrap_or_default();
        let mut pill = div()
            .id(("pinned-gift", self.index))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .pl(px(4.))
            .pr(px(10.))
            .h(px(28.))
            .rounded_full()
            .bg(gpui::Rgba {
                a: if self.open { 0.2 } else { 0.1 },
                ..tint
            })
            .border_1()
            .border_color(gpui::Rgba {
                a: if self.open { 0.8 } else { 0.45 },
                ..tint
            })
            .text_xs()
            .cursor_pointer()
            .hover(|s| s.bg(gpui::Rgba { a: 0.18, ..tint }));
        pill = match images::get(&gift.image_url(), cx) {
            Some(image) => pill.child(img(image).size(px(20.))),
            None => pill.child(div().size(px(20.)).rounded_full().bg(theme::skeleton())),
        };
        pill.child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::name_color(sender.username_color.as_deref()))
                .child(sender.username.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tint)
                .child(ui::kicks(12.))
                .child(format_number_grouped(gift.amount)),
        )
    }
}

/// A pinned gift's card: the gift big, who sent it, their message, and how long it stays pinned.
fn gift_card(event: &GiftEvent, cx: &mut gpui::App) -> AnyElement {
    let tint = gpui::rgb(KICKS);
    let sender = event.sender.clone().unwrap_or_default();
    let gift = event.gift.clone().unwrap_or_default();
    let message = event.message.clone().filter(|m| !m.trim().is_empty());
    let left_min = event
        .expires_at
        .as_deref()
        .and_then(parse_iso_millis)
        .map(|t| (t - now_ms()).max(0) / 60_000);

    let picture = match images::get(&gift.image_url(), cx) {
        Some(image) => img(image).size(px(64.)).into_any_element(),
        None => div()
            .size(px(64.))
            .rounded_full()
            .bg(theme::skeleton())
            .into_any_element(),
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(76.))
                .rounded(px(theme::R_MD))
                .bg(gpui::linear_gradient(
                    160.,
                    gpui::linear_color_stop(gpui::Rgba { a: 0.22, ..tint }, 0.),
                    gpui::linear_color_stop(gpui::Rgba { a: 0.05, ..tint }, 1.),
                ))
                .border_1()
                .border_color(gpui::Rgba { a: 0.35, ..tint })
                .child(picture),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(20.))
                        .child(SharedString::from(gift.name.clone())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tint)
                        .child(ui::kicks(14.))
                        .child(SharedString::from(format!(
                            "{} Kicks",
                            format_number_grouped(gift.amount)
                        ))),
                ),
        );
    let mut from = div().flex().items_center().gap(px(theme::S2)).text_sm();
    let url = crate::ui::images::avatar_or_default(sender.profile_picture.as_deref().unwrap_or_default(), &sender.username);
    from = from.child(widgets::avatar(&url, 24., cx));
    from = from
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::name_color(sender.username_color.as_deref()))
                .child(sender.username.clone()),
        )
        .child(
            div()
                .text_color(theme::muted())
                .child(tx!("chat_gift_from_sent", "sent it")),
        );

    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(theme::S3))
        .child(head)
        .child(from);
    if let Some(message) = message {
        card = card.child(
            div()
                .px(px(theme::S3))
                .py(px(theme::S2))
                .rounded(px(theme::R_SM + 2.))
                .bg(theme::ink(0.06))
                .border_1()
                .border_color(theme::edge())
                .text_sm()
                .line_height(px(20.))
                .child(message),
        );
    }
    if let Some(minutes) = left_min {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_xs()
                .text_color(theme::muted())
                .child(ui::icon("pin", 12.).text_color(theme::dim()))
                .child(txf!(
                    "chat_gift_pinned_left",
                    "Pinned for %s more",
                    crate::system::i18n::minutes_short(minutes.max(1))
                )),
        );
    }
    crate::ui::widgets::pop_in(
        "gift-card",
        theme::menu_pane()
            .relative()
            .child(theme::rim(theme::R_FLOAT))
            .w(px(300.))
            .p(px(theme::S4))
            .mt(px(6.))
            .child(card),
    )
}
