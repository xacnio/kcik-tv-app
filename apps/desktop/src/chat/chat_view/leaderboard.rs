//! The channel leaderboard over the chat: top sub and KICKs gifters by week, month or all time. Folded, one
//! line of chips (the top three of each); open, the full list. Boards load once per channel and again (at most
//! every ten seconds) after gifts arrive.

use super::sheets::icon_picker;
use super::{ChatPanel, Load};
use crate::{system::rt, pages::settings, ui::theme, ui, ui::widgets};
use gpui::{
    ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px,
};
use kciktv_core::api_chat::{Leaderboard, LeaderboardEntry};
use kciktv_core::format::format_number_grouped;
use std::time::{Duration, Instant};

/// The KICKs colour (as in the store).
const KICKS: u32 = 0x00e5ff;
/// Rows shown before the list scrolls.
const ROWS_IN_SIGHT: f32 = 5.;
const ROW_H: f32 = 30.;
/// The least time between two fetches of one board.
const REFRESH_GAP: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Subs,
    Kicks,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Period {
    Week,
    Month,
    Lifetime,
}

impl Period {
    const ALL: [Period; 3] = [Period::Week, Period::Month, Period::Lifetime];

    fn label(self) -> SharedString {
        match self {
            Period::Week => tx!("chat_leaderboard_week", "This week"),
            Period::Month => tx!("chat_leaderboard_month", "This month"),
            Period::Lifetime => tx!("chat_leaderboard_lifetime", "All time"),
        }
    }

    fn of(self, board: &Leaderboard) -> Option<&Vec<LeaderboardEntry>> {
        match self {
            Period::Week => board.week.as_ref(),
            Period::Month => board.month.as_ref(),
            Period::Lifetime => board.lifetime.as_ref(),
        }
    }
}

/// One board (subs or KICKs) for the channel in sight.
#[derive(Default)]
struct Slot {
    load: Load<Leaderboard>,
    /// When the last fetch went out.
    at: Option<Instant>,
    /// Gifts came in since: fetch again once [`REFRESH_GAP`] has passed.
    dirty: bool,
}

impl Slot {
    /// Whether a fetch should go out now.
    fn wants_fetch(&self) -> bool {
        match self.load {
            Load::Idle => true,
            Load::Loading => false,
            _ => self.dirty && self.at.is_none_or(|t| t.elapsed() >= REFRESH_GAP),
        }
    }
}

#[derive(Default)]
pub(super) struct Board {
    tab: Tab,
    /// The period picked; `None`: the first one with names in it.
    period: Option<Period>,
    subs: Slot,
    kicks: Slot,
}

impl Board {
    /// A new channel: its boards are fetched afresh (the tab and period stay).
    pub(super) fn reset(&mut self) {
        self.subs = Slot::default();
        self.kicks = Slot::default();
    }

    /// Gifts arrived: the boards may have moved.
    pub(super) fn gifted(&mut self, tab: Tab) {
        let slot = match tab {
            Tab::Subs => &mut self.subs,
            Tab::Kicks => &mut self.kicks,
        };
        if !matches!(slot.load, Load::Idle) {
            slot.dirty = true;
        }
    }

    fn slot(&self) -> &Slot {
        self.slot_of(self.tab)
    }

    fn slot_of(&self, tab: Tab) -> &Slot {
        match tab {
            Tab::Subs => &self.subs,
            Tab::Kicks => &self.kicks,
        }
    }

    /// The period in sight: the pick if the channel keeps it, else the first kept one with names, else the first.
    fn period(&self, board: &Leaderboard) -> Option<Period> {
        if let Some(p) = self.period.filter(|p| p.of(board).is_some()) {
            return Some(p);
        }
        Period::ALL
            .into_iter()
            .find(|p| p.of(board).is_some_and(|l| !l.is_empty()))
            .or_else(|| Period::ALL.into_iter().find(|p| p.of(board).is_some()))
    }
}

impl ChatPanel {
    /// Sends the fetch a board needs (one at a time per board).
    fn fetch_leaderboard(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if !self.leaderboard.slot_of(tab).wants_fetch() {
            return;
        }
        let Some(slug) = self.slug() else { return };
        let channel_id = self.channel_id;
        if tab == Tab::Kicks && channel_id.is_none() {
            return;
        }
        let slot = match tab {
            Tab::Subs => &mut self.leaderboard.subs,
            Tab::Kicks => &mut self.leaderboard.kicks,
        };
        slot.dirty = false;
        slot.at = Some(Instant::now());
        // A refresh keeps the rows in sight; only a first load shows the skeleton.
        let first = matches!(slot.load, Load::Idle | Load::Failed(_));
        if first {
            slot.load = Load::Loading;
        }
        let done = move |panel: &mut ChatPanel, result: Result<Leaderboard, String>, _: &mut Context<Self>| {
            let slot = match tab {
                Tab::Subs => &mut panel.leaderboard.subs,
                Tab::Kicks => &mut panel.leaderboard.kicks,
            };
            match result {
                Ok(board) => slot.load = Load::Ready(board),
                // A failed refresh keeps the old rows.
                Err(e) if first || !matches!(slot.load, Load::Ready(_)) => slot.load = Load::Failed(e),
                Err(_) => {}
            }
        };
        match tab {
            Tab::Subs => self.act(async move { rt::api().gift_leaderboard(&slug).await }, done, cx),
            Tab::Kicks => {
                let id = channel_id.unwrap_or_default();
                self.act(async move { rt::api().kicks_leaderboard(id).await }, done, cx)
            }
        }
    }

    /// The leaderboard row under the header (None when turned off in the chat settings).
    pub(super) fn leaderboard_panel(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        // A followed chat in the Chats page (or its own window): a conversation, no leaderboard.
        if self.target.is_none() || self.bubbles {
            return None;
        }
        let (shown, open) = {
            let c = settings::get().chat;
            (c.show_leaderboard, c.leaderboard_open)
        };
        if !shown {
            return None;
        }
        if !open {
            return self.leaderboard_chips(cx);
        }
        self.fetch_leaderboard(self.leaderboard.tab, cx);
        let head = div()
            .id("lb-head")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(28.))
            .px(px(theme::S1))
            .rounded(px(theme::R_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(ui::icon("trophy", 14.).text_color(theme::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tx!("chat_leaderboard", "Leaderboard")),
            )
            .child(ui::icon("chevron-up", 16.).text_color(theme::muted()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                settings::update(|s| s.chat.leaderboard_open = false);
                cx.notify();
            }));
        let mut col = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(6.))
            .px(px(theme::S2))
            .py(px(4.))
            .border_b_1()
            .border_color(theme::edge())
            .child(head);
        col = col.child(self.leaderboard_controls(cx)).child(self.leaderboard_list(cx));
        Some(col)
    }

    /// Folded: the top three of each board as chips in one line; nothing while loading or when both are empty or off.
    fn leaderboard_chips(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        self.fetch_leaderboard(Tab::Subs, cx);
        self.fetch_leaderboard(Tab::Kicks, cx);
        let top = |slot: &Slot| -> Vec<LeaderboardEntry> {
            let Load::Ready(board) = &slot.load else { return Vec::new() };
            [&board.week, &board.month, &board.lifetime]
                .into_iter()
                .flatten()
                .find(|l| !l.is_empty())
                .map(|l| l.iter().take(3).cloned().collect())
                .unwrap_or_default()
        };
        let groups: Vec<(Tab, Vec<LeaderboardEntry>)> = [Tab::Subs, Tab::Kicks]
            .into_iter()
            .map(|t| (t, top(self.leaderboard.slot_of(t))))
            .filter(|(_, l)| !l.is_empty())
            .collect();
        if groups.is_empty() {
            return None;
        }
        let mut chips = div()
            .id("lb-chips")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .overflow_x_scroll();
        for (g, (tab, entries)) in groups.into_iter().enumerate() {
            if g > 0 {
                chips = chips.child(div().flex_none().w(px(1.)).h(px(16.)).bg(theme::edge()));
            }
            for (i, e) in entries.into_iter().enumerate() {
                let mark = match tab {
                    Tab::Subs => crate::chat::badges::badge("sub_gifter", Some(e.quantity), None, px(13.), cx)
                        .unwrap_or_else(|| ui::icon("gift", 12.).text_color(theme::accent()).into_any_element()),
                    Tab::Kicks => ui::icon("kicks", 12.).text_color(gpui::rgb(KICKS)).into_any_element(),
                };
                chips = chips.child(
                    div()
                        .id(SharedString::from(format!("lb-chip-{g}-{i}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(5.))
                        .h(px(24.))
                        .pl(px(2.))
                        .pr(px(8.))
                        .rounded_full()
                        .bg(theme::alpha(0xffffff, 0.06))
                        .border_1()
                        .border_color(theme::edge())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::hover()))
                        .child(rank(i + 1))
                        .child(
                            div()
                                .max_w(px(110.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .child(e.username.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .child(compact(e.quantity)),
                        )
                        .child(mark)
                        // A chip opens the full board on its tab.
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            panel.leaderboard.tab = tab;
                            settings::update(|s| s.chat.leaderboard_open = true);
                            cx.notify();
                        })),
                );
            }
        }
        let open = div()
            .id("lb-open")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(ui::icon("chevron-down", 15.).text_color(theme::muted()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                settings::update(|s| s.chat.leaderboard_open = true);
                cx.notify();
            }));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .px(px(theme::S2))
                .py(px(5.))
                .border_b_1()
                .border_color(theme::edge())
                .child(ui::icon("trophy", 13.).text_color(theme::muted()))
                .child(chips)
                .child(open),
        )
    }

    /// The subs / KICKs switch and the period menu.
    fn leaderboard_controls(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let tab = self.leaderboard.tab;
        let pick = |id: &'static str, icon: &'static str, label: SharedString, which: Tab| {
            widgets::segment(id, Some(icon), label, tab == which)
                .h(px(26.))
                .text_xs()
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    panel.leaderboard.tab = which;
                    cx.notify();
                }))
        };
        let tabs = widgets::segmented()
            .flex_1()
            .min_w_0()
            .child(pick("lb-subs", "gift", tx!("chat_leaderboard_subs", "Gifted subs"), Tab::Subs))
            .child(pick("lb-kicks", "kicks", tx!("chat_leaderboard_kicks", "KICKs"), Tab::Kicks));
        let mut row = div().flex().items_center().gap(px(6.)).child(tabs);
        // The period menu, once the board says which periods the channel keeps.
        if let Load::Ready(board) = &self.leaderboard.slot().load {
            let kept: Vec<Period> = Period::ALL.into_iter().filter(|p| p.of(board).is_some()).collect();
            if let Some(current) = self.leaderboard.period(board) {
                let panel = cx.weak_entity();
                row = row.child(icon_picker(
                    "lb-period",
                    "sliders-horizontal",
                    current.label(),
                    false,
                    tx!("chat_leaderboard_period", "Period"),
                    move |mut menu, _, _| {
                        for p in kept.iter().copied() {
                            let panel = panel.clone();
                            menu = menu.item(
                                gpui_component::menu::PopupMenuItem::new(p.label())
                                    .checked(p == current)
                                    .on_click(move |_, _, cx| {
                                        let _ = panel.update(cx, |panel, cx| {
                                            panel.leaderboard.period = Some(p);
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    },
                ));
            }
        }
        row
    }

    /// The ranks, or what stands in for them.
    fn leaderboard_list(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let tab = self.leaderboard.tab;
        let note = |icon: &str, text: SharedString| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .py(px(10.))
                .text_xs()
                .text_color(theme::muted())
                .child(ui::icon(icon, 14.).text_color(theme::dim()))
                .child(text)
                .into_any_element()
        };
        let entries = match &self.leaderboard.slot().load {
            Load::Idle | Load::Loading => {
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children((0..3).map(|i| {
                        div()
                            .h(px(ROW_H - 6.))
                            .rounded(px(theme::R_SM))
                            .bg(theme::sheen(0.05 - i as f32 * 0.012))
                    }))
                    .into_any_element();
            }
            Load::Failed(_) => {
                return div()
                    .id("lb-retry")
                    .cursor_pointer()
                    .child(note("refresh-cw", crate::system::i18n::t("retry")))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        let slot = match panel.leaderboard.tab {
                            Tab::Subs => &mut panel.leaderboard.subs,
                            Tab::Kicks => &mut panel.leaderboard.kicks,
                        };
                        slot.load = Load::Idle;
                        cx.notify();
                    }))
                    .into_any_element();
            }
            Load::Ready(board) => match self.leaderboard.period(board) {
                None => {
                    return note(
                        "eye-off",
                        tx!("chat_leaderboard_off", "This channel turned this leaderboard off"),
                    );
                }
                Some(p) => p.of(board).cloned().unwrap_or_default(),
            },
        };
        if entries.is_empty() {
            return note("trophy", tx!("chat_leaderboard_empty", "No one on the board yet"));
        }
        let mut list = div()
            .id("lb-list")
            .flex()
            .flex_col()
            .max_h(px(ROW_H * ROWS_IN_SIGHT))
            .overflow_y_scroll();
        for (i, e) in entries.into_iter().take(10).enumerate() {
            let name = e.username.clone();
            // Subs: Kick's own sub-gifter badge for that many gifts; KICKs: the coin.
            let mark = match tab {
                Tab::Subs => crate::chat::badges::badge("sub_gifter", Some(e.quantity), None, px(14.), cx)
                    .unwrap_or_else(|| ui::icon("gift", 13.).text_color(theme::accent()).into_any_element()),
                Tab::Kicks => ui::icon("kicks", 13.).text_color(gpui::rgb(KICKS)).into_any_element(),
            };
            list = list.child(
                div()
                    .id(("lb-row", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(theme::S2))
                    .h(px(ROW_H))
                    .px(px(theme::S1))
                    .rounded(px(theme::R_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(rank(i + 1))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_sm()
                            .font_weight(if i < 3 { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .child(e.username.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(4.))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(format_number_grouped(e.quantity))
                            .child(mark),
                    )
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.open_user(&name, "", None, None, cx);
                    })),
            );
        }
        list.into_any_element()
    }
}

/// 310550 → 310K, 2710 → 2.7K, small numbers as they are.
fn compact(n: i64) -> String {
    let short = |v: f64, unit: &str| {
        let s = format!("{v:.1}");
        format!("{}{unit}", s.strip_suffix(".0").unwrap_or(&s))
    };
    match n {
        1_000_000.. => short(n as f64 / 1_000_000., "M"),
        10_000.. => format!("{}K", n / 1000),
        1_000.. => short(n as f64 / 1000., "K"),
        _ => n.to_string(),
    }
}

/// The place: a coloured disc for the first three, a quiet number after.
fn rank(place: usize) -> gpui::Div {
    let medal = match place {
        1 => Some(0xf5c542),
        2 => Some(0xc9d1d9),
        3 => Some(0xd6894a),
        _ => None,
    };
    let d = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded_full()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .child(place.to_string());
    match medal {
        Some(c) => d
            .bg(theme::alpha(c, 0.18))
            .border_1()
            .border_color(theme::alpha(c, 0.45))
            .text_color(gpui::rgb(c)),
        None => d.text_color(theme::dim()),
    }
}
