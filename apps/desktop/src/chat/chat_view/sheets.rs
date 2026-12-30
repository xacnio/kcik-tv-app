//! The panels that slide over the message list, and the ones that aren't moderation, live
//! events or the store: the menu, user cards, active chatters, chat identity, the mentions
//! inbox and the chat rules. Also the small building blocks every sheet uses.

use super::{ChatLine, ChatPanel, Chatter, Load, Sheet, UserCard, line, state};
use crate::root::{Route, go};
use crate::{ui::images, system::rt, account::session, pages::settings, ui::theme, ui, ui::widgets};
use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, ElementId, FontWeight, IntoElement,
    ParentElement, SharedString, Styled, Window, div, img, prelude::*, px,
};
use gpui_component::switch::Switch;
use kciktv_core::api_chat::{ChannelUser, ChatIdentity, PROFILE_COLORS};
use kciktv_core::models::ChatMessage;
use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;
use std::time::Duration;

/// Badges a chat identity may show at once.
const MAX_BADGES: usize = 4;
/// The user card's history: messages fetched (and shown) per "Load more".
const HISTORY_BATCH: usize = 100;
/// Pages "Load all" fetches at most.
const HISTORY_MAX_PAGES: usize = 200;

/// A length as mobile words it: "2 days 3 hours 5 minutes".
fn remaining_text(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    let (d, h, m, sec) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60, s % 60);
    let mut parts: Vec<String> = Vec::new();
    for (n, key) in [
        (d, "duration_days"),
        (h, "duration_hours"),
        (m, "duration_minutes"),
    ] {
        if n > 0 {
            parts.push(crate::system::i18n::tf(key, &[&n]).to_string());
        }
    }
    if sec > 0 || parts.is_empty() {
        parts.push(crate::system::i18n::tf("duration_seconds", &[&sec]).to_string());
    }
    parts.join(" ")
}

pub(super) fn load_state<T>(result: Result<T, String>) -> Load<T> {
    match result {
        Ok(v) => Load::Ready(v),
        Err(e) => Load::Failed(e),
    }
}

/// A titled group inside a sheet.
pub(super) fn section(title: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .child(widgets::caps_label(title))
}

/// A titled group with a small icon, on a card.
pub(super) fn section_card(icon: &str, title: impl Into<SharedString>) -> gpui::Div {
    div()
        .relative()
        .child(theme::rim(theme::R_MD))
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .p(px(theme::S3))
        .rounded(px(theme::R_MD))
        .bg(theme::glass_fill())
        .border_1()
        .border_color(theme::edge())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::icon(icon, 13.).text_color(theme::accent()))
                .child(widgets::caps_label(title)),
        )
}

/// A compact picker: `label` (with `icon`) and a caret; `build` makes its menu on each open (showing the current choice).
pub(super) fn picker(
    id: impl Into<ElementId>,
    icon: Option<&str>,
    label: impl Into<SharedString>,
    build: impl Fn(
        gpui_component::menu::PopupMenu,
        &mut gpui::Window,
        &mut gpui::Context<gpui_component::menu::PopupMenu>,
    ) -> gpui_component::menu::PopupMenu
    + 'static,
) -> impl IntoElement {
    use gpui_component::Sizable;
    use gpui_component::button::Button;
    use gpui_component::menu::DropdownMenu;
    let label: SharedString = label.into();
    let mut button = Button::new(id).outline().small().dropdown_caret(true);
    if !label.is_empty() {
        button = button.label(label);
    }
    if let Some(icon) = icon {
        button = button.icon(
            gpui_component::Icon::empty().path(SharedString::from(format!("icons/{icon}.svg"))),
        );
    }
    button.dropdown_menu_with_anchor(gpui::Corner::TopRight, move |menu, window, cx| {
        build(
            menu.min_w(px(200.)).max_h(px(360.)).scrollable(true),
            window,
            cx,
        )
    })
}

/// [`picker`] as a title bar's round icon button, with `label` after the icon when given ("5/12"); green while `on`.
pub(super) fn icon_picker(
    id: impl Into<ElementId>,
    icon: &str,
    label: impl Into<SharedString>,
    on: bool,
    tip: SharedString,
    build: impl Fn(
        gpui_component::menu::PopupMenu,
        &mut gpui::Window,
        &mut gpui::Context<gpui_component::menu::PopupMenu>,
    ) -> gpui_component::menu::PopupMenu
    + 'static,
) -> impl IntoElement {
    use gpui_component::button::{Button, ButtonVariants};
    use gpui_component::menu::DropdownMenu;
    let label: SharedString = label.into();
    let tint = if on {
        theme::accent().into()
    } else {
        theme::muted()
    };
    let mut button = Button::new(id)
        .ghost()
        .tooltip(tip)
        .h(px(32.))
        .min_w(px(32.))
        .rounded_full()
        .border_1()
        .border_color(if on {
            theme::alpha(theme::accent_hex(), 0.4)
        } else {
            theme::edge()
        })
        .bg(if on {
            theme::selected()
        } else {
            theme::sheen(0.04)
        })
        .text_color(tint)
        .icon(
            gpui_component::Icon::empty()
                .path(SharedString::from(format!("icons/{icon}.svg")))
                .text_color(tint),
        );
    if !label.is_empty() {
        button = button.label(label).px(px(10.)).text_xs();
    }
    button.dropdown_menu_with_anchor(gpui::Corner::TopRight, move |menu, window, cx| {
        build(
            menu.min_w(px(200.)).max_h(px(360.)).scrollable(true),
            window,
            cx,
        )
    })
}

/// How many a sheet or widget lists, beside its title.
pub(super) fn count_badge(n: usize) -> gpui::Div {
    div()
        .flex_none()
        .px(px(7.))
        .rounded_full()
        .bg(theme::ink(0.08))
        .border_1()
        .border_color(theme::edge())
        .text_xs()
        .text_color(theme::muted())
        .child(SharedString::from(n.to_string()))
}

/// A compact quiet button with an icon.
pub(super) fn action_icon(
    id: impl Into<ElementId>,
    icon: &str,
    label: impl Into<SharedString>,
) -> gpui::Stateful<gpui::Div> {
    widgets::button_icon(id, Some(icon), label)
        .h(px(30.))
        .px(px(10.))
        .text_xs()
}

/// A text field filling its container's width.
pub(super) fn input(
    state: &gpui::Entity<gpui_component::input::InputState>,
    height: f32,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(gpui_component::input::Input::new(state).h(px(height)))
}

/// A text field with a leading icon.
pub(super) fn input_icon(
    state: &gpui::Entity<gpui_component::input::InputState>,
    icon: &str,
    height: f32,
) -> gpui::Div {
    div().w_full().flex().flex_col().child(
        gpui_component::input::Input::new(state)
            .h(px(height))
            .prefix(ui::icon(icon, 14.).text_color(theme::dim())),
    )
}

/// Nothing to show: an icon and a line of text.
pub(super) fn empty_state(icon: &str, text: impl Into<SharedString>) -> AnyElement {
    div()
        .w_full()
        .py(px(28.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(ui::icon(icon, 24.).text_color(theme::dim()))
        .child(
            div()
                .max_w(px(260.))
                .text_sm()
                .text_center()
                .text_color(theme::muted())
                .child(text.into()),
        )
        .into_any_element()
}

pub(super) fn empty(text: impl Into<SharedString>) -> AnyElement {
    empty_state("inbox", text)
}

/// A failed load.
pub(super) fn failed(text: impl Into<SharedString>) -> AnyElement {
    widgets::error_note(text).into_any_element()
}

/// Skeleton rows while a list loads.
pub(super) fn loading_rows(id: &'static str, rows: usize) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::S2))
        .children((0..rows).map(|i| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .p(px(theme::S2))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .child(ui::skeleton(
                    ElementId::NamedInteger(id.into(), (i * 2) as u64),
                    px(28.),
                    px(28.),
                    14.,
                ))
                .child(
                    div()
                        .flex_1()
                        .child(ui::skeleton_lines(&format!("{id}-{i}"), 2, 10.)),
                )
        }))
        .into_any_element()
}

/// A row in a list (menu entries, tools).
pub(super) fn menu_item(
    id: impl Into<ElementId>,
    icon: &str,
    label: impl Into<SharedString>,
    count: usize,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .h(px(38.))
        .rounded(px(theme::R_MD))
        .text_sm()
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
        .child(ui::icon(icon, 16.).text_color(theme::muted()))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
        .when(count > 0, |d| {
            d.child(
                div()
                    .px(px(7.))
                    .rounded_full()
                    .bg(theme::accent_fill())
                    .text_color(theme::on_accent())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(count.to_string())),
            )
        })
        .child(ui::icon("chevron-right", 14.).text_color(theme::dim()))
}

/// The user card's banner height.
const BANNER_H: f32 = 72.;
/// The user card's message history box (its list) height.
const HISTORY_H: f32 = 240.;

/// The card's picture on a disc of the sheet's colour, over the banner's edge.
fn card_disc(el: impl IntoElement) -> gpui::Div {
    div()
        .flex_none()
        .p(px(3.))
        .rounded_full()
        .bg(theme::bg())
        .child(el)
}

/// A fact with an icon (user card).
fn fact(icon: &str, tint: gpui::Hsla, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_sm()
        .text_color(theme::muted())
        .child(ui::icon(icon, 14.).text_color(tint))
        .child(div().flex_1().min_w_0().child(text.into()))
}

fn random() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    h.finish()
}

/// The role a chatter is listed under.
fn role(badges: &[(String, Option<i64>)]) -> usize {
    let has = |k: &str| badges.iter().any(|(b, _)| b == k);
    if has("broadcaster") {
        0
    } else if has("moderator") {
        1
    } else if has("vip") {
        2
    } else if has("og") {
        3
    } else {
        4
    }
}

fn role_name(role: usize) -> SharedString {
    match role {
        0 => tx!("chat_role_broadcaster", "Broadcaster"),
        1 => tx!("chat_role_mods", "Moderators"),
        2 => tx!("chat_role_vips", "VIPs"),
        3 => tx!("chat_role_ogs", "OGs"),
        _ => tx!("chat_role_viewers", "Viewers"),
    }
}

const FILTERS: [&str; 7] = [
    "all",
    "moderator",
    "vip",
    "og",
    "subscriber",
    "founder",
    "verified",
];

/// Active chatters' groupings and sorts (the keys saved in the chat settings).
const GROUPINGS: [&str; 4] = ["role", "badge", "alpha", "none"];
const SORTS: [&str; 4] = ["messages", "name", "level", "recent"];
/// Chatters drawn at most.
const MAX_CHATTERS: usize = 400;
/// The badge order of the badge grouping; others after, none last.
const BADGE_ORDER: [&str; 11] = [
    "broadcaster",
    "moderator",
    "vip",
    "og",
    "founder",
    "verified",
    "staff",
    "subscriber",
    "sub_gifter",
    "sidekick",
    "bot",
];

fn badge_rank(kind: &str) -> usize {
    BADGE_ORDER
        .iter()
        .position(|k| *k == kind)
        .unwrap_or(BADGE_ORDER.len())
}

fn grouping_name(key: &str) -> SharedString {
    match key {
        "badge" => tx!("active_chatters_grouping_badge", "Badge"),
        "alpha" => tx!("active_chatters_grouping_alphabet", "A-Z"),
        "none" => tx!("active_chatters_grouping_none", "None"),
        _ => tx!("active_chatters_grouping_role", "Role"),
    }
}

fn sort_name(key: &str) -> SharedString {
    match key {
        "name" => tx!("active_chatters_sort_name", "Name"),
        "level" => tx!("active_chatters_sort_level", "Level"),
        "recent" => tx!("active_chatters_sort_recent", "Last seen"),
        _ => tx!("active_chatters_sort_messages", "Messages"),
    }
}

fn filter_name(key: &str) -> SharedString {
    match key {
        "moderator" => tx!("chat_filter_mods", "Mods"),
        "vip" => tx!("chat_filter_vips", "VIPs"),
        "og" => tx!("chat_filter_ogs", "OGs"),
        "subscriber" => tx!("chat_filter_subs", "Subs"),
        "founder" => tx!("chat_filter_founders", "Founders"),
        "verified" => tx!("chat_filter_verified", "Verified"),
        _ => tx!("chat_filter_all", "All"),
    }
}

fn sheet_icon(sheet: Sheet) -> &'static str {
    match sheet {
        Sheet::User => "circle-user",
        Sheet::Message => "message-square",
        Sheet::Mod => "shield",
        Sheet::Bans => "ban",
        Sheet::ModLog => "history",
        Sheet::Activity => "activity",
        Sheet::Chatters => "users",
        Sheet::Rewards => "points",
        Sheet::Queue => "inbox",
        Sheet::Gifts => "kicks",
        Sheet::Identity => "palette",
        Sheet::Mentions => "at-sign",
        Sheet::Rules => "book-open",
        Sheet::CreatePoll => "vote",
        Sheet::CreatePrediction | Sheet::Prediction => "trophy",
        Sheet::BannedWords => "message-square-off",
        Sheet::AiModeration => "bot",
        Sheet::Raid => "rocket",
        Sheet::Goals => "target",
        Sheet::Settings => "sliders-horizontal",
        Sheet::Captions => "captions",
        Sheet::CrossBan => "shield-ban",
    }
}

impl ChatPanel {
    pub(super) fn render_sheet(
        &mut self,
        sheet: Sheet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if sheet == Sheet::Mod {
            self.ensure_custom_input(window, cx);
        }
        let title: SharedString = match sheet {
            Sheet::User => self.user_card.name.clone().into(),
            Sheet::Message => tx!("chat_message", "Message"),
            Sheet::Mod => tx!("chat_moderation", "Moderation"),
            Sheet::Bans => tx!("chat_banned_users", "Banned users"),
            Sheet::ModLog => tx!("chat_mod_log", "Mod log"),
            Sheet::Activity => tx!("chat_activity", "Activity"),
            Sheet::Chatters => tx!("chat_active_chatters", "Active chatters"),
            Sheet::Rewards => tx!("chat_channel_points", "Channel points"),
            Sheet::Queue => tx!("chat_reward_queue", "Reward queue"),
            Sheet::Gifts => tx!("chat_send_kicks", "Send Kicks"),
            Sheet::Identity => tx!("chat_identity", "Chat identity"),
            Sheet::Mentions => tx!("chat_mentions", "Mentions"),
            Sheet::Rules => tx!("chat_rules", "Chat rules"),
            Sheet::CreatePoll => tx!("chat_new_poll", "New poll"),
            Sheet::CreatePrediction => tx!("chat_new_prediction", "New prediction"),
            Sheet::Prediction => tx!("chat_prediction", "Prediction"),
            Sheet::BannedWords => tx!("mod_banned_words", "Blocked words"),
            Sheet::AiModeration => tx!("mod_ai_moderation", "AI chat moderation"),
            Sheet::Raid => tx!("mod_raid", "Raid a channel"),
            Sheet::Goals => tx!("mod_goals", "Set goals"),
            Sheet::Settings => tx!("chat_settings", "Chat settings"),
            Sheet::Captions => crate::system::i18n::t("transcript_title"),
            Sheet::CrossBan => tx!("xban_title", "Cross-ban"),
        };
        let count = (sheet == Sheet::Chatters).then(|| self.chatters.len());
        let body = match sheet {
            Sheet::User => self.user_sheet(cx),
            Sheet::Message => self.message_sheet(cx),
            Sheet::Mod => self.mod_sheet(cx),
            Sheet::Bans => self.bans_sheet(cx),
            Sheet::ModLog | Sheet::Activity => self.feed_sheet(sheet, cx),
            Sheet::Chatters => self.chatters_sheet(cx),
            Sheet::Rewards => self.rewards_sheet(cx),
            Sheet::Queue => self.queue_sheet(cx),
            Sheet::Gifts => self.gifts_sheet(cx),
            Sheet::Identity => self.identity_sheet(cx),
            Sheet::Mentions => self.mentions_sheet(cx),
            Sheet::Rules => self.rules_sheet(cx),
            Sheet::CreatePoll => self.create_poll_sheet(cx),
            Sheet::CreatePrediction => self.create_prediction_sheet(cx),
            Sheet::Prediction => self.prediction_sheet(cx),
            Sheet::BannedWords => self.banned_words_sheet(cx),
            Sheet::AiModeration => self.ai_moderation_sheet(cx),
            Sheet::Raid => self.raid_sheet(cx),
            Sheet::Goals => self.goals_sheet(cx),
            Sheet::Settings => self.settings_sheet(cx),
            Sheet::Captions => self.captions_sheet(cx),
            Sheet::CrossBan => self.cross_ban_sheet(cx),
        };
        let refresh: Option<fn(&mut ChatPanel, &mut Context<ChatPanel>)> = match sheet {
            Sheet::Bans => Some(|p, cx| p.load_bans(cx)),
            Sheet::ModLog => Some(|p, cx| p.load_modlog(cx)),
            Sheet::Activity => Some(|p, cx| p.load_activity(cx)),
            Sheet::Queue => Some(|p, cx| p.load_queue(cx)),
            Sheet::Rewards => Some(|p, cx| p.load_rewards(cx)),
            Sheet::CreatePrediction => Some(|p, cx| p.load_recent_predictions(cx)),
            Sheet::BannedWords => Some(|p, cx| p.load_banned_words(cx)),
            Sheet::AiModeration => Some(|p, cx| p.load_moderation_rules(cx)),
            Sheet::Raid => Some(|p, cx| p.load_raid_list(cx)),
            Sheet::Goals => Some(|p, cx| p.load_goals(cx)),
            _ => None,
        };
        let mut header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S2))
            .h(px(50.))
            .pl(px(theme::S3))
            .pr(px(theme::S2))
            .border_b_1()
            .border_color(theme::edge())
            .child(widgets::icon_tile(sheet_icon(sheet), 28., theme::accent()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(count, |d, n| d.child(count_badge(n)))
            // The feeds' count and filter, the ban list's count: in the title bar, not over the list.
            .when(
                matches!(sheet, Sheet::ModLog | Sheet::Activity | Sheet::Bans),
                |d| d.children(self.sheet_head_extra(sheet, cx)),
            );
        if let Some(refresh) = refresh {
            header = header.child(
                super::glass_button(
                    "sheet-refresh",
                    "refresh-cw",
                    tx!("chat_refresh", "Refresh"),
                    false,
                )
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| refresh(panel, cx))),
            );
        }
        header = header.child(
            super::glass_button("sheet-close", "x", tx!("chat_close", "Close"), false)
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.close_sheet(cx))),
        );
        // The settings drawer: in the flow under the messages, a bit over half the height.
        let drawer = sheet.is_drawer();
        // A drawer is always in the chat (never in the page's dock).
        let docked = self.docked && !drawer;
        let (share, most) = sheet.drawer_height();
        let side = sheet == Sheet::User && self.card_side();
        // Over the chat the user card is as tall as it is (as Kick's), from the top; its history has a
        // height of its own.
        let hug = sheet == Sheet::User && !side && !drawer;
        // Beside the conversation the user card doesn't scroll as a whole: its message history does.
        // The captions feed always scrolls itself (it follows the newest line).
        let fixed = (sheet == Sheet::User && side) || sheet == Sheet::Captions;
        // Drawn after it was closed: it sinks back (see `closing_drawer`).
        let closing = drawer && self.sheet != Some(sheet);
        div()
            .id("chat-sheet")
            .map(|d| {
                if docked && hug {
                    // Under the player: the user card from the dock's top, as tall as it is.
                    d.relative().w_full().max_h_full()
                } else if docked {
                    // Under the player: it fills the dock.
                    d.relative().size_full()
                } else if side {
                    d.relative().flex_none().w(px(360.)).h_full()
                } else if drawer {
                    // The chat's width, on the composer: it grows up from there (see the animation).
                    d.relative()
                        .flex_none()
                        .w_full()
                        .h(gpui::relative(share))
                        .max_h(px(most))
                        .overflow_hidden()
                } else if hug {
                    d.absolute()
                        .top(px(2.))
                        .left(px(6.))
                        .right(px(6.))
                        .max_h(gpui::relative(0.98))
                } else {
                    d.absolute()
                        .top(px(2.))
                        .left(px(6.))
                        .right(px(6.))
                        .bottom(px(6.))
                }
            })
            .flex()
            .flex_col()
            // Over the chat: a thick glass card. No blur: the list isn't drawn under an open sheet, so there is
            // nothing to frost (and a blur here would be paid with every video frame).
            .map(|d| {
                if hug {
                    // The messages go on under it: opaque, lifted off them.
                    d.bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(gpui::rgb(0x242424), 0.),
                        gpui::linear_color_stop(gpui::rgb(0x191919), 1.),
                    ))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.45),
                        offset: gpui::point(px(0.), px(10.)),
                        blur_radius: px(28.),
                        spread_radius: px(0.),
                    }])
                } else {
                    d.bg(theme::float_fill())
                }
            })
            .map(|d| {
                if side {
                    // A flat column beside the conversation: one line between them.
                    d.border_l_1().border_color(theme::edge())
                } else if drawer {
                    // Flat on the composer: rounded at the top, one line over it.
                    d.rounded_t(px(theme::R_FLOAT))
                        .border_t_1()
                        .border_color(theme::edge_strong())
                } else {
                    d.rounded(px(theme::R_FLOAT))
                        .border_1()
                        .border_color(theme::edge_strong())
                        .child(theme::rim(theme::R_FLOAT))
                }
            })
            .occlude()
            // The user card has its own head (its banner, with the close button on it).
            .when(sheet != Sheet::User, |d| d.child(header))
            .child(
                div()
                    .id("sheet-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .when(hug, |d| d.flex_initial())
                    .min_h_0()
                    .when(!fixed, |d| d.overflow_y_scroll())
                    .when(sheet != Sheet::User, |d| d.p(px(theme::S3)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .when(fixed, |d| d.flex_1().min_h_0())
                            .child(body),
                    ),
            )
            .when(self.sheet_has_flash(), |d| d.children(self.flash_bar(true)))
            .with_animation(
                (
                    if closing {
                        "chat-sheet-close"
                    } else {
                        "chat-sheet-open"
                    },
                    self.sheet_seq as usize,
                ),
                Animation::new(Duration::from_millis(if closing {
                    super::DRAWER_CLOSE_MS
                } else if drawer {
                    220
                } else {
                    170
                }))
                .with_easing(gpui::ease_out_quint()),
                move |el, delta| {
                    if closing {
                        let left = 1. - delta;
                        el.h(gpui::relative(share * left))
                            .max_h(px(most * left))
                            .opacity(0.35 + 0.65 * left)
                    } else if side {
                        el.opacity(delta).left(px((1. - delta) * 16.))
                    } else if drawer {
                        // Rises from the composer, pushing the messages up as it grows.
                        el.h(gpui::relative(share * delta))
                            .max_h(px(most * delta))
                            .opacity(0.35 + 0.65 * delta)
                    } else {
                        el.opacity(delta)
                            .top(px(if docked { 0. } else { 2. } + (1. - delta) * 14.))
                    }
                },
            )
            .into_any_element()
    }

    /// The ⋯ menu's entries: only what has no button of its own (mentions, chatters, points, Kicks and mod tools do).
    pub(super) fn menu_entries(&self) -> Vec<(&'static str, SharedString, Sheet, usize)> {
        let mut entries = Vec::new();
        if self.rules.is_some() {
            entries.push((
                "book-open",
                tx!("chat_rules", "Chat rules"),
                Sheet::Rules,
                0,
            ));
        }
        entries.push((
            "captions",
            crate::system::i18n::t("transcript_title"),
            Sheet::Captions,
            0,
        ));
        if session::signed_in() {
            entries.push((
                "palette",
                tx!("chat_identity", "Chat identity"),
                Sheet::Identity,
                0,
            ));
        }
        entries
    }

    // ---- user card ----

    pub(super) fn open_user_from_line(&mut self, line: &Arc<ChatLine>, cx: &mut Context<Self>) {
        if line.name.is_empty() {
            return;
        }
        let (name, slug, color) = (line.name.to_string(), line.slug.clone(), line.color.clone());
        self.open_user(&name, &slug, color, Some(line.clone()), cx);
    }

    pub(super) fn open_user(
        &mut self,
        name: &str,
        slug: &str,
        color: Option<String>,
        line: Option<Arc<ChatLine>>,
        cx: &mut Context<Self>,
    ) {
        let Some(channel) = self.slug() else { return };
        let slug = if slug.is_empty() {
            name.to_lowercase()
        } else {
            slug.to_string()
        };
        // Opened from a message: its sender's id is known, so their history needn't wait for the profile.
        let known_id = line.as_ref().map(|l| l.sender_id).filter(|id| *id > 0);
        self.user_card = UserCard {
            name: name.to_string(),
            slug: slug.clone(),
            color,
            line,
            info: Load::Loading,
            messages: Load::Loading,
            banner: None,
            streak: None,
        };
        self.extras.history = Default::default();
        self.extras.card_mod = 0;
        self.card_list.reset(0);
        self.cancel_confirm();
        if self.sheet != Some(Sheet::User) {
            self.sheet_seq += 1;
        }
        self.close_ext_panel();
        self.sheet = Some(Sheet::User);
        let channel_id = self.channel_id;
        if let (Some(id), Some(_), true) = (known_id, channel_id, session::signed_in()) {
            self.extras.history.user_id = Some(id);
            self.load_user_history(false, cx);
        }
        // Kick looks the user up by username (the slug 404s for names with underscores).
        let username = name.to_string();
        let username_for_pic = username.clone();
        // Their channel's banner (as Kick's card has it): its own look-up, the card doesn't wait for it.
        {
            let slug = slug.clone();
            let for_slug = slug.clone();
            self.act(
                async move { rt::api().channel(&slug).await },
                move |panel, result, cx| {
                    if panel.user_card.slug != for_slug {
                        return;
                    }
                    panel.user_card.banner = result.ok().and_then(|c| {
                        // Drawn as a strip ~360 px wide: asked for at 720, not as uploaded.
                        c.banner_image
                            .and_then(|b| b.url.or(b.src))
                            .filter(|u| !u.trim().is_empty())
                            .map(|u| kciktv_core::format::cdn_sized(&u, 720, 80))
                    });
                    cx.notify();
                },
                cx,
            );
        }
        self.act(
            async move { rt::api().channel_user(&channel, &username).await },
            move |panel, result, cx| {
                if panel.user_card.slug != slug {
                    return;
                }
                let user_id = result.as_ref().ok().and_then(|u| u.id);
                let banned = result.as_ref().is_ok_and(|u| u.is_banned());
                if let Ok(u) = &result {
                    // The card's picture is the newest: the chat bubbles show it from now.
                    super::avatars::put(&username_for_pic, u.profile_pic.as_deref());
                    if let Some(name) = u.username.clone().filter(|n| !n.is_empty()) {
                        panel.user_card.name = name;
                    }
                }
                panel.user_card.info = load_state(result);
                // Who banned them and when, when the card doesn't say: the ban list has it.
                if banned
                    && panel.can_moderate()
                    && !matches!(panel.bans, Load::Ready(_) | Load::Loading)
                {
                    panel.load_bans(cx);
                }
                // Their daily-reward streak (Kick's card shows it).
                if let (Some(user_id), true) = (user_id, session::signed_in()) {
                    let for_slug = slug.clone();
                    panel.act(
                        async move { rt::api().user_streak(user_id).await },
                        move |panel, result, cx| {
                            if panel.user_card.slug == for_slug {
                                panel.user_card.streak = result.ok().filter(|d| *d > 0);
                                cx.notify();
                            }
                        },
                        cx,
                    );
                }
                match (user_id, channel_id, session::signed_in()) {
                    // Already loading (or loaded) from the message's sender id.
                    (Some(user_id), Some(_), true)
                        if panel.extras.history.user_id == Some(user_id) => {}
                    (Some(user_id), Some(_), true) => {
                        panel.extras.history.user_id = Some(user_id);
                        panel.load_user_history(false, cx);
                    }
                    _ => {
                        let lines = panel.seen_lines_of(&slug);
                        panel.set_card_lines(lines);
                    }
                }
            },
            cx,
        );
        cx.notify();
    }

    /// More of the user's history from Kick: the first pages (~100 messages), then the next; `all` keeps going ("Load all").
    pub(super) fn load_user_history(&mut self, all: bool, cx: &mut Context<Self>) {
        let h = &self.extras.history;
        let (Some(user_id), Some(channel_id), Some(channel)) =
            (h.user_id, self.channel_id, self.slug())
        else {
            return;
        };
        if h.busy {
            return;
        }
        let first = !h.api || !matches!(self.user_card.messages, Load::Ready(_));
        let cursor = if first { None } else { h.cursor.clone() };
        if !first && cursor.is_none() {
            return;
        }
        self.extras.history.busy = true;
        let asked = cursor.clone();
        let slug = self.user_card.slug.clone();
        self.act(
            async move {
                let api = rt::api();
                let mut cursor = cursor;
                let mut out: Vec<ChatMessage> = Vec::new();
                for _ in 0..HISTORY_MAX_PAGES {
                    let page = match api
                        .user_messages_page(channel_id, user_id, &channel, cursor.clone())
                        .await
                    {
                        Ok(page) => page,
                        Err(e) if out.is_empty() => return Err(e),
                        Err(_) => break,
                    };
                    let messages = page.messages();
                    let next = page.cursor().map(str::to_string);
                    let got = messages.len();
                    // Older pages go before.
                    out.splice(0..0, messages);
                    let stuck = next == cursor;
                    cursor = next;
                    // One page at a time (it shows at once; the next comes after it), all of them for "Load all".
                    if cursor.is_none() || got == 0 || stuck || !all {
                        break;
                    }
                }
                Ok((out, cursor))
            },
            move |panel, result, cx| {
                if panel.user_card.slug != slug {
                    return;
                }
                let h = &mut panel.extras.history;
                h.busy = false;
                // A page that brought lines: the one before it comes next, until the usual batch is in.
                let mut more = false;
                match result {
                    Ok((messages, cursor)) => {
                        more = !all && !messages.is_empty() && cursor.is_some() && cursor != asked;
                        h.cursor = cursor;
                        h.api = true;
                        let mut lines: Vec<Arc<ChatLine>> = Vec::with_capacity(messages.len());
                        for m in &messages {
                            h.seq += 1;
                            let mut l = ChatLine::from_message(m);
                            l.seq = 1_000_000 + h.seq;
                            lines.push(Arc::new(l));
                        }
                        let ready = matches!(panel.user_card.messages, Load::Ready(_));
                        if first || !ready {
                            panel.set_card_lines(lines);
                        } else {
                            // An older page: before the lines held, the view staying on the line it shows.
                            lines.retain(|l| l.id.is_empty() || !h.ids.contains(&l.id));
                            h.ids.extend(lines.iter().map(|l| l.id.clone()));
                            let added = lines.len();
                            let scrolled = h.scrolled;
                            if let Load::Ready(old) = &mut panel.user_card.messages {
                                lines.append(old);
                                *old = lines;
                            }
                            if scrolled {
                                panel.card_list.splice(0..0, added);
                            } else {
                                // On the newest line: it stays there.
                                let count = panel.card_list.item_count() + added;
                                panel.card_list.reset(count);
                            }
                        }
                    }
                    Err(e) => {
                        if first {
                            let lines = panel.seen_lines_of(&slug);
                            panel.set_card_lines(lines);
                        } else {
                            panel.flash(e, true);
                        }
                    }
                }
                let held = match &panel.user_card.messages {
                    Load::Ready(lines) => lines.len(),
                    _ => HISTORY_BATCH,
                };
                if more && held < HISTORY_BATCH {
                    panel.load_user_history(false, cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    /// The user's messages still in the list.
    fn seen_lines_of(&self, slug: &str) -> Vec<Arc<ChatLine>> {
        self.lines
            .iter()
            .filter(|l| !l.notice && l.system.is_none() && l.slug.eq_ignore_ascii_case(slug))
            .cloned()
            .collect()
    }

    /// The user's ban or timeout: permanent or time left, who, why and when; Unban for mods.
    fn ban_card(&self, info: &ChannelUser, name: &str, cx: &mut Context<Self>) -> gpui::Div {
        let b = info.banned.clone().unwrap_or_default();
        let s = |p: &str| {
            b.pointer(p)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        let listed = match &self.bans {
            Load::Ready(items) => items
                .iter()
                .find(|i| {
                    i.banned_user
                        .as_ref()
                        .and_then(|u| u.username.as_deref())
                        .is_some_and(|u| u.eq_ignore_ascii_case(name))
                })
                .cloned(),
            _ => None,
        };
        let details = listed.as_ref().and_then(|l| l.details.clone());
        let permanent = b
            .get("permanent")
            .and_then(serde_json::Value::as_bool)
            .or(details.as_ref().map(|d| d.permanent))
            .unwrap_or(false);
        let by = s("/banner/username")
            .or_else(|| s("/banned_by/username"))
            .or_else(|| {
                listed
                    .as_ref()
                    .and_then(|l| l.banned_by.as_ref())
                    .and_then(|u| u.username.clone())
            })
            .or_else(|| {
                b.get("banner_id")
                    .and_then(serde_json::Value::as_i64)
                    .map(|id| id.to_string())
            });
        let reason = s("/reason")
            .or_else(|| details.as_ref().and_then(|d| d.reason.clone()))
            .filter(|r| !r.eq_ignore_ascii_case("No reason provided"));
        let at = s("/created_at")
            .or_else(|| details.as_ref().and_then(|d| d.banned_at.clone()))
            .and_then(|d| kciktv_core::format::parse_iso_millis(&d));
        let until = s("/expires_at")
            .or_else(|| details.as_ref().and_then(|d| d.expires_at.clone()))
            .and_then(|d| kciktv_core::format::parse_iso_millis(&d));
        let tint = theme::danger();
        let line = |icon: &str, text: SharedString| {
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .text_xs()
                .text_color(theme::muted())
                .child(
                    div()
                        .pt(px(1.))
                        .child(ui::icon(icon, 12.).text_color(theme::dim())),
                )
                .child(div().flex_1().min_w_0().child(text))
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(theme::S3))
            .rounded(px(theme::R_MD))
            .bg(gpui::Rgba { a: 0.08, ..tint })
            .border_1()
            .border_color(gpui::Rgba { a: 0.35, ..tint })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        ui::icon(if permanent { "ban" } else { "hourglass" }, 15.).text_color(tint),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(tint)
                            .child(if permanent {
                                tx!("ban_permanent", "Permanent Ban")
                            } else {
                                tx!("ban_timeout", "Time-out")
                            }),
                    ),
            );
        if !permanent {
            if let Some(left) = until
                .map(|t| t - kciktv_core::format::now_ms())
                .filter(|l| *l > 0)
            {
                card = card.child(line(
                    "timer",
                    txf!(
                        "ban_remaining_format",
                        "Remaining: %s",
                        remaining_text(left)
                    ),
                ));
            }
        }
        if let Some(by) = by {
            card = card.child(line(
                "shield",
                txf!("ban_banned_by_format", "Banned by: %s", by),
            ));
        }
        if let Some(reason) = reason {
            card = card.child(line(
                "message-square",
                txf!("ban_reason_format", "Reason: %s", reason),
            ));
        }
        if let Some(at) = at {
            card = card.child(line(
                "calendar",
                txf!(
                    "ban_date_format",
                    "Date: %s",
                    format!("{} {}", line::local_date(at), line::local_time(at, false))
                ),
            ));
        }
        if self.can_moderate() {
            let who = name.to_string();
            card = card.child(div().flex().pt(px(2.)).child(
                action_icon("card-unban", "user-check", tx!("chat_unban", "Unban")).on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.unban(&who, cx)),
                ),
            ));
        }
        card
    }

    /// Over the history's oldest end: loading, mods' "Load all", or "All loaded"; older pages load on scrolling to the top.
    fn history_status(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let h = &self.extras.history;
        let count = match &self.user_card.messages {
            Load::Ready(lines) => lines.len(),
            _ => return None,
        };
        let more = h.api && h.cursor.is_some();
        let row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.));
        if h.busy {
            return Some(
                row.child(ui::spinner("history-spin", 14.)).child(
                    div()
                        .text_xs()
                        .text_color(theme::muted())
                        .child(tx!("history_loading", "Loading...")),
                ),
            );
        }
        if !more {
            return (h.api && count > 0).then(|| {
                row.child(ui::icon("circle-check", 12.).text_color(theme::dim()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::dim())
                            .child(tx!("history_all_loaded", "All Loaded")),
                    )
            });
        }
        self.can_moderate().then(|| {
            row.child(
                action_icon(
                    "history-all",
                    "history",
                    tx!("chat_load_all_history", "Load all history"),
                )
                .on_click(
                    cx.listener(|panel, _: &ClickEvent, _, cx| panel.load_user_history(true, cx)),
                ),
            )
        })
    }

    /// One line of the user card's history (the list draws only the ones in sight).
    fn render_card_line(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let line = match &self.user_card.messages {
            Load::Ready(lines) => lines.get(ix).cloned(),
            _ => None,
        };
        let Some(line) = line else {
            return div().into_any_element();
        };
        div()
            .w_full()
            .pb(px(2.))
            .pr(px(10.))
            .child(
                div()
                    .px(px(4.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(theme::hover()))
                    .child(self.line_body(&line, cx)),
            )
            .into_any_element()
    }

    /// The card's history replaced (a new card, the first page): the list starts at its newest line.
    fn set_card_lines(&mut self, lines: Vec<Arc<ChatLine>>) {
        self.card_list.reset(lines.len());
        self.extras.history.ids = lines.iter().map(|l| l.id.clone()).collect();
        self.user_card.messages = Load::Ready(lines);
    }

    /// The user card, as Kick's: banner, picture, name and badges, join/follow dates, round actions, moderation, messages.
    fn user_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let card_name = self.user_card.name.clone();
        let card_slug = self.user_card.slug.clone();
        let name_color = theme::name_color(self.user_card.color.as_deref());
        // Rounded like the sheet when it floats over the chat; square beside it or under the player.
        let side = self.card_side();
        let round = !side;
        let mut ban_card: Option<gpui::Div> = None;

        let v2 = self.card_badges_v2();
        let level = v2.iter().filter_map(|b| b.metadata.as_ref()?.level).max();
        let tier = level.and_then(crate::account::skins::tier);
        let mut badges = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(5.));
        if let Some(level) = level {
            let color = tier
                .as_ref()
                .map(|t| gpui::Hsla::from(gpui::rgb(t.to)))
                .unwrap_or(theme::muted().into());
            badges = badges.child(
                div()
                    .flex_none()
                    .px(px(6.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(color.opacity(0.16))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(tf_level(level)),
            );
        }
        // When they joined Kick / followed / subscribed: small columns under the name.
        let mut stats: Vec<(SharedString, SharedString, bool)> = Vec::new();
        let avatar: AnyElement;
        match &self.user_card.info {
            Load::Ready(info) => {
                let pic = info
                    .profile_pic
                    .clone()
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| kciktv_core::format::default_avatar_url(&card_name));
                let ring = widgets::avatar_ring(&pic, 60., false, cx).border_color(
                    tier.as_ref()
                        .map(|t| gpui::Hsla::from(gpui::rgb(t.from)))
                        .unwrap_or(name_color.opacity(0.6)),
                );
                avatar = crate::ui::picture_view::zoomable(card_disc(ring).id("card-avatar"), &pic)
                    .into_any_element();
                let list: Vec<(String, Option<i64>)> = info
                    .badges
                    .iter()
                    .map(|b| (b.badge_type.clone(), b.count))
                    .collect();
                for (i, (kind, count)) in list.iter().enumerate() {
                    if let Some(b) = self.badge_with_tip(("card-badge", i), kind, *count, 20., cx) {
                        badges = badges.child(b);
                    }
                }
                for (i, b) in v2.iter().enumerate() {
                    let Some(image) = b
                        .image_url
                        .as_deref()
                        .and_then(|u| images::still(u, 20., cx))
                    else {
                        continue;
                    };
                    let tip: SharedString = b.name.clone().unwrap_or_default().into();
                    badges = badges.child(
                        div()
                            .id(("card-badge-v2", i))
                            .child(
                                gpui::img(image)
                                    .size(px(20.))
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                            .when(!tip.is_empty(), |d| {
                                d.tooltip(move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                })
                            }),
                    );
                }
                if let Some(joined) = info
                    .created_at
                    .as_deref()
                    .and_then(kciktv_core::format::parse_iso_millis)
                {
                    stats.push((
                        tx!("card_joined", "Joined"),
                        line::local_date(joined).into(),
                        true,
                    ));
                }
                match info
                    .following_since
                    .as_deref()
                    .and_then(kciktv_core::format::parse_iso_millis)
                {
                    Some(since) => stats.push((
                        tx!("card_following", "Following"),
                        line::local_date(since).into(),
                        true,
                    )),
                    None => stats.push((
                        tx!("card_following", "Following"),
                        tx!("chat_not_following", "Not following"),
                        false,
                    )),
                }
                if let Some(months) = info.subscribed_for.filter(|m| *m > 0) {
                    stats.push((
                        tx!("card_subscribed", "Subscribed"),
                        txf!("card_months", "%d mo", months),
                        true,
                    ));
                }
                if info.is_banned() {
                    ban_card = Some(self.ban_card(info, &card_name, cx));
                }
            }
            Load::Failed(e) => {
                avatar = card_disc(widgets::avatar(
                    &kciktv_core::format::default_avatar_url(&card_name),
                    60.,
                    cx,
                ))
                .into_any_element();
                stats.push((
                    tx!("chat_error", "Error"),
                    txf!("chat_profile_failed", "Couldn't load the profile: %s", e),
                    false,
                ));
            }
            _ => {
                avatar = card_disc(div().child(ui::skeleton("card-avatar", px(60.), px(60.), 30.)))
                    .into_any_element();
                badges = badges.child(ui::skeleton("card-badges", px(70.), px(18.), 4.));
            }
        }
        if let Some(days) = self.user_card.streak {
            badges = badges.child(
                div()
                    .id("card-streak")
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .h(px(20.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .bg(gpui::Hsla::from(gpui::rgb(0xFF8A3D)).opacity(0.14))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(gpui::rgb(0xFF8A3D))
                    .child(ui::icon("flame", 12.).text_color(gpui::rgb(0xFF8A3D)))
                    .child(SharedString::from(days.to_string()))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(crate::system::i18n::tf(
                            "account_streak_days",
                            &[&days],
                        ))
                        .build(window, cx)
                    }),
            );
        }

        // The banner (their channel's), else the theme they wear on Kick, else a wash of their name's colour.
        let skin = match &self.user_card.info {
            Load::Ready(info) => info.id.and_then(|id| crate::account::skins::user_skin(id, cx)),
            _ => None,
        };
        let banner = self
            .user_card
            .banner
            .as_deref()
            .and_then(|url| crate::ui::images::get(url, cx));
        let radius = if round { theme::R_FLOAT } else { 0. };
        let close = div()
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .rounded_full()
            .bg(gpui::hsla(0., 0., 0., 0.45))
            .child(
                super::glass_button("sheet-close", "x", tx!("chat_close", "Close"), false)
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.close_sheet(cx))),
            );
        let strip = div()
            .relative()
            .w_full()
            .h(px(BANNER_H))
            .flex_none()
            .overflow_hidden()
            .rounded_t(px(radius))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(name_color.opacity(0.30), 0.),
                gpui::linear_color_stop(name_color.opacity(0.06), 1.),
            ))
            .when(banner.is_none(), |d| {
                d.children(skin.map(|url| crate::account::skins::shaded_backdrop(url, radius)))
            })
            .when_some(banner, |d, image| {
                d.child(
                    gpui::img(image)
                        .w_full()
                        .h(px(BANNER_H))
                        .object_fit(gpui::ObjectFit::Cover),
                )
            })
            // Fades into the card under it.
            .child(
                div().absolute().left_0().right_0().bottom_0().h(px(36.)).bg(
                    gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.), 0.),
                        gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.35), 1.),
                    ),
                ),
            )
            .child(close);

        let mut stat_row = div().flex().justify_center().gap(px(theme::S6));
        for (label, value, on) in stats {
            stat_row = stat_row.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(1.))
                    .min_w_0()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if on { theme::muted() } else { theme::dim() })
                            .truncate()
                            .child(value),
                    ),
            );
        }

        // Round actions, names in their tooltips.
        let mut actions = div().flex().justify_center().items_center().gap(px(theme::S2));
        if session::signed_in() {
            let name = card_name.clone();
            actions = actions.child(
                super::glass_button("card-mention", "at-sign", tx!("chat_mention", "Mention"), false)
                    .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                        panel.sheet = None;
                        panel.insert_text(&format!("@{name} "), window, cx);
                    })),
            );
            if let Some(l) = self
                .user_card
                .line
                .clone()
                .filter(|l| !l.id.is_empty() && !l.notice)
            {
                actions = actions.child(
                    super::glass_button("card-reply", "reply", tx!("chat_reply", "Reply"), false)
                        .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                            panel.start_reply_to(&l, window, cx)
                        })),
                );
            }
        }
        let name = card_name.clone();
        actions = actions.child(
            super::glass_button("card-copy", "copy", tx!("chat_copy_name", "Copy name"), false)
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(name.clone()));
                    panel.flash(tx!("chat_copied", "Copied"), false);
                    cx.notify();
                })),
        );
        let root = self.root.clone();
        let slug = card_slug.clone();
        actions = actions.child(
            super::glass_button("card-channel", "tv", tx!("chat_channel", "Channel"), false)
                .on_click(move |_, _, cx| go(&root, Route::Channel { slug: slug.clone() }, cx)),
        );

        let head = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .px(px(theme::S3))
            .mt(px(-33.))
            .child(avatar)
            .child(
                div()
                    .max_w_full()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .text_color(name_color)
                    .truncate()
                    .child(card_name.clone()),
            )
            .child(badges)
            .child(stat_row)
            .child(actions.mt(px(2.)));

        let mut top = div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .pb(px(theme::S2))
            .child(strip)
            .child(head);
        if let Some(card) = ban_card {
            top = top.child(div().px(px(theme::S3)).child(card));
        }
        if self.can_moderate() && !self.is_me(None, &card_name) {
            top = top.child(div().px(px(theme::S3)).child(self.card_moderation(&card_name, cx)));
        }

        // Their messages: a quiet box, its title and paging on one line.
        let api = self.extras.history.api;
        let status = self.history_status(cx);
        let mut recent = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(theme::S2))
            .rounded(px(theme::R_MD))
            .bg(theme::ink(0.03))
            .border_1()
            .border_color(theme::edge())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(4.))
                    .child(widgets::caps_label(if api {
                        tx!("message_history_all", "Message History (All)")
                    } else {
                        tx!("message_history_session", "Message History (Session)")
                    }))
                    .children(status),
            );
        // The same height loading, empty or full: the card doesn't grow when the messages come.
        let area = div().relative().w_full().overflow_hidden().map(|d| {
            if side {
                d.flex_1().min_h_0()
            } else {
                d.flex_none().h(px(HISTORY_H))
            }
        });
        let area = match &self.user_card.messages {
            Load::Ready(lines) if lines.is_empty() => area.flex().items_center().justify_center().child(
                empty_state(
                    "message-square-off",
                    tx!("chat_no_messages_yet", "No messages here yet."),
                ),
            ),
            Load::Ready(_) => {
                // Oldest at the top, newest at the bottom (where it opens); only the lines in sight are drawn,
                // so any length scrolls smoothly. Only the history scrolls, with a thumb.
                let list = gpui::list(
                    self.card_list.clone(),
                    cx.processor(|panel, ix: usize, _, cx| panel.render_card_line(ix, cx)),
                )
                .size_full();
                area.child(list).child(
                    div().absolute().inset_0().child(
                        gpui_component::scroll::Scrollbar::vertical(&self.card_list)
                            .id("card-scrollbar")
                            .scrollbar_show(gpui_component::scroll::ScrollbarShow::Always),
                    ),
                )
            }
            Load::Failed(e) => area
                .flex()
                .items_center()
                .justify_center()
                .child(failed(e.clone())),
            // Shimmer lines filling the box, at the bottom like the messages will be.
            _ => area
                .flex()
                .flex_col()
                .justify_end()
                .px(px(4.))
                .child(ui::skeleton_lines("card-recent", 12, 12.)),
        };
        recent = recent.child(area);
        // The history inset by its wrapper's padding (the box is as wide as the card's content).
        let recent = div()
            .flex()
            .flex_col()
            .px(px(theme::S3))
            .pb(px(theme::S3))
            .child(recent);
        if side {
            // Beside the conversation: the profile on top (scrolling on its own when it can't fit), the
            // history filling the rest.
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(top.id("card-top").flex_none().max_h(gpui::relative(0.7)).overflow_y_scroll())
                .child(recent.flex_1().min_h(px(180.)))
                .into_any_element();
        }
        if !self.docked {
            // Over the chat: as tall as it is.
            return div()
                .flex()
                .flex_col()
                .child(top)
                .child(recent)
                .into_any_element();
        }
        // Side by side where there is room (under the player): the profile, then its recent messages.
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .child(top.flex_1().flex_basis(px(260.)).min_w(px(240.)))
            .child(recent.flex_1().flex_basis(px(320.)).min_w(px(260.)).pt(px(theme::S3)))
            .into_any_element()
    }

    /// The card's moderation, as Kick's: Ban and Timeout rows that open to their controls (one at a time).
    fn card_moderation(&mut self, user: &str, cx: &mut Context<Self>) -> gpui::Div {
        let open = self.extras.card_mod;
        let banned = matches!(&self.user_card.info, Load::Ready(info) if info.is_banned());
        let row = |id: &'static str, which: u8, icon: &'static str, label: SharedString, danger: bool| {
            let on = open == which;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(36.))
                .px(px(theme::S3))
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .child(ui::icon(icon, 15.).text_color(if danger && on {
                    theme::danger()
                } else if on {
                    theme::accent()
                } else {
                    theme::muted()
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(label),
                )
                .child(
                    ui::icon(if on { "chevron-up" } else { "chevron-down" }, 15.)
                        .text_color(theme::dim()),
                )
        };
        let toggle = move |which: u8| {
            move |panel: &mut ChatPanel, _: &ClickEvent, _: &mut Window, cx: &mut Context<ChatPanel>| {
                panel.extras.card_mod = if panel.extras.card_mod == which { 0 } else { which };
                cx.notify();
            }
        };
        let mut card = div()
            .flex()
            .flex_col()
            .rounded(px(theme::R_MD))
            .overflow_hidden()
            .bg(theme::glass_fill())
            .border_1()
            .border_color(theme::edge())
            .child(
                row(
                    "card-mod-ban",
                    1,
                    "ban",
                    if banned {
                        tx!("chat_unban", "Unban")
                    } else {
                        tx!("chat_ban", "Ban")
                    },
                    true,
                )
                .on_click(cx.listener(toggle(1))),
            );
        if open == 1 {
            card = card.child(
                div()
                    .px(px(theme::S3))
                    .pb(px(theme::S3))
                    .child(self.ban_controls(user, banned, cx)),
            );
        }
        card = card.child(div().h(px(1.)).bg(theme::edge())).child(
            row(
                "card-mod-timeout",
                2,
                "hourglass",
                tx!("chat_timeout", "Timeout"),
                false,
            )
            .on_click(cx.listener(toggle(2))),
        );
        if open == 2 {
            card = card.child(
                div()
                    .px(px(theme::S3))
                    .pb(px(theme::S3))
                    .child(self.timeout_controls(user, cx)),
            );
        }
        card
    }

    // ---- chatters ----

    pub(super) fn chatters_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self
            .forms
            .chatter_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let filter = self.chatter_filter;
        let prefs = settings::get().chat;
        let grouping = GROUPINGS
            .iter()
            .find(|g| **g == prefs.chatters_grouping)
            .copied()
            .unwrap_or("role");
        let sort = SORTS
            .iter()
            .find(|s| **s == prefs.chatters_sort)
            .copied()
            .unwrap_or("messages");
        let desc = prefs.chatters_sort_desc;
        // Who, how grouped and in what order: a picker each on one line.
        let panel = cx.weak_entity();
        let filter_menu = {
            let panel = panel.clone();
            picker(
                "chatters-filter",
                Some("users"),
                filter_name(filter),
                move |mut menu, _, _| {
                    for key in FILTERS.iter().copied() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(filter_name(key))
                                .checked(filter == key)
                                .on_click(move |_, _, cx| {
                                    let _ = panel.update(cx, |p, cx| {
                                        p.chatter_filter = key;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            )
        };
        // Grouping and sorting, kept between runs.
        let group_menu = {
            let panel = panel.clone();
            picker(
                "chatters-group",
                Some("list"),
                grouping_name(grouping),
                move |mut menu, _, _| {
                    menu = menu.label(tx!("active_chatters_grouping", "Grouping"));
                    for g in GROUPINGS.iter().copied() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(grouping_name(g))
                                .checked(grouping == g)
                                .on_click(move |_, _, cx| {
                                    settings::update(|s| s.chat.chatters_grouping = g.to_string());
                                    let _ = panel.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    menu
                },
            )
        };
        let sort_menu = {
            let panel = panel.clone();
            picker(
                "chatters-sort",
                Some(if desc {
                    "sort-descending"
                } else {
                    "sort-ascending"
                }),
                sort_name(sort),
                move |mut menu, _, _| {
                    menu = menu.label(tx!("active_chatters_sort", "Sort"));
                    for s in SORTS.iter().copied() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(sort_name(s))
                                .checked(sort == s)
                                .on_click(move |_, _, cx| {
                                    settings::update(|p| p.chat.chatters_sort = s.to_string());
                                    let _ = panel.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    let panel = panel.clone();
                    menu.separator().item(
                        gpui_component::menu::PopupMenuItem::new(tx!(
                            "active_chatters_sort_direction",
                            "Reverse sort order"
                        ))
                        .checked(!desc)
                        .on_click(move |_, _, cx| {
                            settings::update(|p| p.chat.chatters_sort_desc = !desc);
                            let _ = panel.update(cx, |_, cx| cx.notify());
                        }),
                    )
                },
            )
        };
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(filter_menu)
            .child(group_menu)
            .child(sort_menu);
        let mut people: Vec<Chatter> = self
            .chatters
            .values()
            .filter(|c| query.is_empty() || c.name.to_lowercase().contains(&query))
            .filter(|c| {
                filter == "all"
                    || c.badges
                        .iter()
                        .any(|(b, _)| b == filter || (filter == "moderator" && b == "broadcaster"))
            })
            .cloned()
            .collect();
        people.sort_by(|a, b| {
            let order = match sort {
                "name" => std::cmp::Ordering::Equal,
                "level" => a.level.cmp(&b.level).then(a.messages.cmp(&b.messages)),
                "recent" => a.last_ms.cmp(&b.last_ms),
                _ => a.messages.cmp(&b.messages).then(a.last_ms.cmp(&b.last_ms)),
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if desc { order.reverse() } else { order }
        });
        let total_messages: u32 = people.iter().map(|c| c.messages).sum();
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(input_icon(&self.forms.chatter_search, "search", 34.))
            .child(controls);
        if people.is_empty() {
            let text = if self.chatters.is_empty() {
                tx!("active_chatters_empty", "No one has chatted yet")
            } else {
                tx!("active_chatters_no_results", "No one matches these filters")
            };
            return col.child(empty_state("search-x", text)).into_any_element();
        }
        col = col.child(
            div()
                .px(px(6.))
                .text_xs()
                .text_color(theme::dim())
                .child(txf!(
                    "active_chatters_summary",
                    "%1$d chatters · %2$d messages",
                    people.len(),
                    total_messages
                )),
        );
        // Sections: (title, badge to show, members), in order.
        let mut sections: Vec<(SharedString, Option<String>, Vec<Chatter>)> = Vec::new();
        match grouping {
            "role" => {
                for r in 0..5 {
                    let members: Vec<Chatter> = people
                        .iter()
                        .filter(|c| role(&c.badges) == r)
                        .cloned()
                        .collect();
                    sections.push((role_name(r), None, members));
                }
            }
            "badge" => {
                let mut by: Vec<(usize, String, Vec<Chatter>)> = Vec::new();
                for c in &people {
                    let key = c
                        .badges
                        .iter()
                        .map(|(k, _)| k.clone())
                        .min_by_key(|k| badge_rank(k))
                        .unwrap_or_default();
                    match by.iter_mut().find(|(_, k, _)| *k == key) {
                        Some((_, _, list)) => list.push(c.clone()),
                        None => by.push((
                            if key.is_empty() {
                                usize::MAX
                            } else {
                                badge_rank(&key)
                            },
                            key,
                            vec![c.clone()],
                        )),
                    }
                }
                by.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                for (_, key, members) in by {
                    let title = if key.is_empty() {
                        tx!("badge_name_none", "No badge")
                    } else {
                        crate::chat::badges::label(&key)
                    };
                    sections.push((title, (!key.is_empty()).then_some(key), members));
                }
            }
            "alpha" => {
                let mut by: std::collections::BTreeMap<String, Vec<Chatter>> = Default::default();
                for c in &people {
                    let first = c
                        .name
                        .chars()
                        .next()
                        .filter(|ch| ch.is_alphabetic())
                        .map(|ch| ch.to_uppercase().collect::<String>())
                        .unwrap_or_else(|| "#".into());
                    by.entry(first).or_default().push(c.clone());
                }
                for (letter, members) in by {
                    sections.push((letter.into(), None, members));
                }
            }
            _ => sections.push((SharedString::default(), None, people)),
        }
        let mut drawn = 0usize;
        for (s, (title, badge, members)) in sections.into_iter().enumerate() {
            if members.is_empty() || drawn >= MAX_CHATTERS {
                continue;
            }
            if grouping != "none" {
                let messages: u32 = members.iter().map(|c| c.messages).sum();
                let mut header = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pt(px(theme::S2))
                    .px(px(6.));
                if let Some(b) = badge.as_deref().and_then(|b| badges_icon(b, cx)) {
                    header = header.child(b);
                }
                col = col.child(
                    header
                        .child(widgets::caps_label(title))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::dim())
                                .child(SharedString::from(members.len().to_string())),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.))
                                .text_xs()
                                .text_color(theme::dim())
                                .child(ui::icon("message-square", 10.).text_color(theme::dim()))
                                .child(SharedString::from(messages.to_string())),
                        ),
                );
            }
            for c in members {
                if drawn >= MAX_CHATTERS {
                    break;
                }
                let i = drawn;
                drawn += 1;
                let (name, slug, color) = (c.name.to_string(), c.slug.clone(), c.color.clone());
                let mut row = div()
                    .id(("chatter", s * 100_000 + i))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .h(px(30.))
                    .px(px(6.))
                    .rounded(px(theme::R_SM))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.open_user(&name, &slug, color.clone(), None, cx)
                    }));
                for (k, (kind, count)) in c.badges.iter().enumerate() {
                    if let Some(b) =
                        self.badge_with_tip(("chatter-badge", i * 8 + k), kind, *count, 16., cx)
                    {
                        row = row.child(b);
                    }
                }
                row = row
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::name_color(c.color.as_deref()))
                            .child(c.name.clone()),
                    )
                    .when(c.level > 0, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .px(px(5.))
                                .rounded_full()
                                .bg(theme::ink(0.08))
                                .text_xs()
                                .text_color(theme::muted())
                                .child(ui::icon("award", 10.).text_color(theme::muted()))
                                .child(SharedString::from(c.level.to_string())),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .text_xs()
                            .text_color(theme::dim())
                            .child(ui::icon("message-square", 11.).text_color(theme::dim()))
                            .child(SharedString::from(c.messages.to_string())),
                    );
                col = col.child(row);
            }
        }
        col.into_any_element()
    }

    // ---- chat identity ----

    pub(super) fn load_identity(&mut self, cx: &mut Context<Self>) {
        let (Some(channel_id), Some(user)) = (self.channel_id, session::user()) else {
            self.identity = Load::Failed(t_sign_in());
            return;
        };
        self.identity = Load::Loading;
        self.act(
            async move { rt::api().chat_identity(channel_id, user.id).await },
            |panel, result, _| {
                if let Ok(identity) = &result {
                    panel.identity_badges = identity
                        .badges
                        .iter()
                        .filter(|b| b.active)
                        .map(|b| b.badge_type.clone())
                        .collect();
                    panel.identity_v2 = identity
                        .badges_v2
                        .iter()
                        .filter(|b| b.selected == Some(true))
                        .filter_map(|b| b.name.clone())
                        .collect();
                    panel.identity_color = identity.color.clone();
                }
                panel.identity = load_state(result);
            },
            cx,
        );
    }

    fn save_identity(&mut self, cx: &mut Context<Self>) {
        let (Some(channel_id), Some(user)) = (self.channel_id, session::user()) else {
            return;
        };
        let badges = self.identity_badges.clone();
        let v2 = self.identity_v2.clone();
        let color = self
            .identity_color
            .clone()
            .unwrap_or_else(|| PROFILE_COLORS[0].to_string());
        self.call(
            tx!("chat_identity_saved", "Chat identity saved"),
            async move {
                rt::api()
                    .update_chat_identity(channel_id, user.id, &badges, &v2, &color)
                    .await
            },
            cx,
        );
    }

    /// Gives the user a new random name colour, keeping the badges (after each sent message).
    pub(super) fn random_name_color(&mut self, cx: &mut Context<Self>) {
        let (Some(channel_id), Some(user)) = (self.channel_id, session::user()) else {
            return;
        };
        self.act(
            async move {
                let api = rt::api();
                let identity: ChatIdentity = api.chat_identity(channel_id, user.id).await?;
                let badges: Vec<String> = identity
                    .badges
                    .iter()
                    .filter(|b| b.active)
                    .map(|b| b.badge_type.clone())
                    .collect();
                let v2: Vec<String> = identity
                    .badges_v2
                    .iter()
                    .filter(|b| b.selected == Some(true))
                    .filter_map(|b| b.name.clone())
                    .collect();
                let current = identity.color.unwrap_or_default();
                let choices: Vec<&str> = PROFILE_COLORS
                    .iter()
                    .copied()
                    .filter(|c| !c.eq_ignore_ascii_case(&current))
                    .collect();
                let color = choices[(random() % choices.len() as u64) as usize].to_string();
                api.update_chat_identity(channel_id, user.id, &badges, &v2, &color)
                    .await?;
                Ok(color)
            },
            |panel, result, _| match result {
                Ok(color) => panel.identity_color = Some(color),
                Err(e) => log::warn!("random name colour: {e}"),
            },
            cx,
        );
    }

    fn identity_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let identity = match &self.identity {
            Load::Ready(identity) => identity.clone(),
            Load::Failed(e) => return failed(e.clone()),
            _ => return loading_rows("identity-load", 3),
        };
        let chosen = self.identity_badges.len() + self.identity_v2.len();
        let current = self.identity_color.clone().unwrap_or_default();
        let me = session::user().map(|u| u.username).unwrap_or_default();

        // A preview of how the name will look in chat.
        let mut preview = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(theme::S3))
            .py(px(10.))
            .rounded(px(theme::R_MD))
            .bg(theme::bg())
            .border_1()
            .border_color(theme::edge())
            .text_sm();
        for (i, kind) in self.identity_badges.clone().iter().enumerate() {
            let count = identity
                .badges
                .iter()
                .find(|b| &b.badge_type == kind)
                .and_then(|b| b.count);
            if let Some(b) = self.badge(kind, count, 18., cx) {
                preview = preview.child(div().id(("id-prev", i)).child(b));
            }
        }
        for name in &self.identity_v2 {
            if let Some(url) = identity
                .badges_v2
                .iter()
                .find(|b| b.name.as_ref() == Some(name))
                .and_then(|b| b.image_url.clone())
            {
                if let Some(image) = images::get(&url, cx) {
                    preview = preview.child(img(image).size(px(18.)));
                }
            }
        }
        preview = preview
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::name_color(Some(&current)))
                    .child(me),
            )
            .child(div().text_color(theme::dim()).child(":"))
            .child(
                div()
                    .text_color(theme::muted())
                    .child(tx!("chat_identity_sample", "Hello chat!")),
            );

        let mut badges = div().flex().flex_wrap().gap(px(6.));
        let mut any = false;
        for (i, b) in identity.badges.iter().enumerate() {
            any = true;
            let kind = b.badge_type.clone();
            let on = self.identity_badges.contains(&kind);
            let label = badges_label(&kind, b.text.as_deref());
            let mut tile = badge_tile(("id-badge", i), on);
            if let Some(art) = self.badge(&kind, b.count, 18., cx) {
                tile = tile.child(art);
            }
            badges = badges.child(tile.child(label).on_click(cx.listener(
                move |panel, _: &ClickEvent, _, cx| {
                    if let Some(pos) = panel.identity_badges.iter().position(|k| *k == kind) {
                        panel.identity_badges.remove(pos);
                    } else if panel.identity_badges.len() + panel.identity_v2.len() < MAX_BADGES {
                        panel.identity_badges.push(kind.clone());
                    } else {
                        panel.flash(txf!("chat_max_badges", "Up to %d badges", MAX_BADGES), true);
                    }
                    cx.notify();
                },
            )));
        }
        for (i, b) in identity.badges_v2.iter().enumerate() {
            let Some(name) = b.name.clone() else { continue };
            any = true;
            let on = self.identity_v2.contains(&name);
            let label: SharedString = name.replace(['_', '-'], " ").into();
            let mut tile = badge_tile(("id-badge2", i), on);
            if let Some(image) = b
                .image_url
                .as_deref()
                .and_then(|u| images::still(u, 18., cx))
            {
                tile = tile.child(img(image).size(px(18.)));
            }
            badges = badges.child(tile.child(label).on_click(cx.listener(
                move |panel, _: &ClickEvent, _, cx| {
                    if let Some(pos) = panel.identity_v2.iter().position(|k| *k == name) {
                        panel.identity_v2.remove(pos);
                    } else if panel.identity_badges.len() + panel.identity_v2.len() < MAX_BADGES {
                        panel.identity_v2.push(name.clone());
                    } else {
                        panel.flash(txf!("chat_max_badges", "Up to %d badges", MAX_BADGES), true);
                    }
                    cx.notify();
                },
            )));
        }
        if !any {
            badges = badges.child(
                div()
                    .text_sm()
                    .text_color(theme::muted())
                    .child(tx!("chat_no_badges", "No badges in this channel.")),
            );
        }
        let badge_card = section_card("award", tx!("chat_badges", "Badges"))
            .child(
                div()
                    .text_xs()
                    .text_color(if chosen >= MAX_BADGES {
                        theme::warning()
                    } else {
                        theme::muted()
                    })
                    .child(txf!(
                        "chat_badges_shown",
                        "%1$d/%2$d shown",
                        chosen,
                        MAX_BADGES
                    )),
            )
            .child(badges);

        let mut colors = div().flex().flex_wrap().gap(px(6.));
        for (i, c) in PROFILE_COLORS.iter().enumerate() {
            let c = c.to_string();
            let on = c.eq_ignore_ascii_case(&current);
            colors = colors.child(
                div()
                    .id(("id-color", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded_full()
                    .bg(theme::name_color(Some(&c)))
                    .border_2()
                    .border_color(if on { theme::text() } else { gpui::rgba(0) })
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::muted()))
                    .when(on, |d| {
                        d.child(ui::icon("check", 13.).text_color(gpui::rgb(0x111111)))
                    })
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.identity_color = Some(c.clone());
                        cx.notify();
                    })),
            );
        }
        let color_card = section_card("palette", tx!("chat_name_colour", "Name colour"))
            .child(colors)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .pt(px(4.))
                    .text_sm()
                    .child(div().flex_1().child(tx!(
                        "chat_random_colour",
                        "New random colour after each message"
                    )))
                    .child(
                        Switch::new("id-random")
                            .checked(settings::get().chat.random_name_color)
                            .on_click(|on, window, _| {
                                let on = *on;
                                settings::update(|s| s.chat.random_name_color = on);
                                window.refresh();
                            }),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(preview)
            .child(badge_card)
            .child(color_card)
            .child(
                div().flex().child(
                    widgets::primary_button_icon(
                        "id-save",
                        Some("check"),
                        tx!("chat_save", "Save"),
                    )
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.save_identity(cx))),
                ),
            )
            .into_any_element()
    }

    // ---- mentions and rules ----

    fn mentions_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(slug) = self.slug() else {
            return empty(tx!("chat_no_channel", "No channel"));
        };
        let saved = state::mentions(&slug);
        if saved.is_empty() {
            return empty_state(
                "at-sign",
                tx!(
                    "chat_no_mentions",
                    "Nobody has mentioned you in this chat yet."
                ),
            );
        }
        let s = slug.clone();
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().text_xs().text_color(theme::dim()).child(txf!("mentions_count_format", "%d messages", saved.len())))
                    .child(action_icon("mentions-clear", "trash-2", tx!("chat_clear", "Clear")).on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        let s = s.clone();
                        panel.ask_confirm(
                            "mentions-clear",
                            tx!("mentions_clear_confirm_msg", "This will permanently delete all mention history for this channel."),
                            tx!("chat_clear", "Clear"),
                            true,
                            move |_, cx| {
                                state::clear_mentions(&s);
                                cx.notify();
                            },
                            cx,
                        );
                    }))),
            )
            .children(self.confirm_row("mentions-clear", cx));
        let signed_in = session::signed_in();
        for (i, m) in saved.into_iter().rev().enumerate() {
            let small = |id: &'static str, icon: &str, tip: SharedString| {
                widgets::icon_button((id, i), icon, tip).size(px(24.))
            };
            let mut tools = div().flex().items_center().gap(px(2.));
            if signed_in && !m.id.is_empty() {
                let m2 = m.clone();
                tools = tools.child(
                    small("mention-reply", "reply", tx!("reply", "Reply")).on_click(cx.listener(
                        move |panel, _: &ClickEvent, window, cx| {
                            let line = ChatLine {
                                id: m2.id.clone(),
                                name: m2.name.clone().into(),
                                slug: m2.slug.clone(),
                                sender_id: m2.sender_id,
                                content: if m2.content.is_empty() {
                                    m2.text.clone()
                                } else {
                                    m2.content.clone()
                                },
                                ..Default::default()
                            };
                            panel.start_reply_to(&line, window, cx);
                        },
                    )),
                );
            }
            if !m.id.is_empty() {
                let id = m.id.clone();
                tools =
                    tools.child(
                        small(
                            "mention-goto",
                            "arrow-right",
                            tx!("go_to_message", "Go to message"),
                        )
                        .on_click(cx.listener(
                            move |panel, _: &ClickEvent, _, cx| panel.go_to_message(&id, cx),
                        )),
                    );
            }
            let (gone, s) = (m.clone(), slug.clone());
            tools = tools.child(
                small("mention-delete", "x", tx!("delete", "Delete")).on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        state::remove_mention(&s, &gone);
                        cx.notify();
                    },
                )),
            );
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(theme::S3))
                    .py(px(theme::S2))
                    .relative()
                    .rounded(px(theme::R_MD))
                    .bg(super::tinted_fill(super::MENTION))
                    .border_1()
                    .border_color(theme::alpha(super::MENTION, 0.3))
                    .child(super::tint_rim(theme::R_MD, super::MENTION))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::name_color(m.color.as_deref()))
                                    .child(m.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .font_family(theme::FONT_MONO)
                                    .text_color(theme::dim())
                                    .child(format!(
                                        "{} {}",
                                        line::local_date(m.ms),
                                        line::local_time(m.ms, false)
                                    )),
                            )
                            .child(tools),
                    )
                    .child(div().text_sm().child(m.text.clone())),
            );
        }
        col.into_any_element()
    }

    /// Scrolls the chat to a message still in it (from the mentions inbox).
    fn go_to_message(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sync_list();
        let Some(ix) = self.lines.iter().position(|l| l.id == id) else {
            self.flash(
                tx!(
                    "chat_message_not_loaded",
                    "That message isn't in the chat anymore."
                ),
                true,
            );
            cx.notify();
            return;
        };
        if !self.docked {
            self.close_sheet(cx);
        }
        self.list.scroll_to(gpui::ListOffset {
            item_ix: ix.saturating_sub(1),
            offset_in_item: px(0.),
        });
        self.paused = true;
        cx.notify();
    }

    fn rules_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(rules) = self.rules.clone() else {
            return empty_state(
                "book-open",
                tx!("chat_no_rules", "This channel has no chat rules."),
            );
        };
        let mut col = div().flex().flex_col().gap(px(theme::S3)).child(
            div()
                .p(px(theme::S3))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .text_sm()
                .line_height(px(21.))
                .child({
                    let panel = cx.weak_entity();
                    super::links::linkified("rules-sheet-text", &rules, move |url, _, cx| {
                        let _ = panel.update(cx, |panel, cx| panel.open_link(url, cx));
                    })
                }),
        );
        if !self.rules_agreed {
            col = col.child(
                div().flex().child(
                    widgets::primary_button_icon(
                        "rules-agree-sheet",
                        Some("check"),
                        tx!("chat_agree", "I agree"),
                    )
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.agree_rules(cx))),
                ),
            );
        } else {
            col = col.child(fact(
                "circle-check",
                theme::accent().into(),
                tx!("chat_rules_agreed", "You agreed to these rules."),
            ));
        }
        col.into_any_element()
    }
}

fn t_sign_in() -> String {
    tx!("chat_sign_in_first", "Sign in first.").to_string()
}

/// The name shown for a badge type.
fn badges_label(kind: &str, text: Option<&str>) -> SharedString {
    match crate::chat::badges::asset(kind, None) {
        Some(_) => crate::chat::badges::label(kind),
        None => text
            .map(|t| SharedString::from(t.to_string()))
            .unwrap_or_else(|| crate::chat::badges::label(kind)),
    }
}

/// A small badge picture for a filter chip.
fn badges_icon(kind: &str, cx: &mut Context<ChatPanel>) -> Option<AnyElement> {
    crate::chat::badges::badge(kind, None, None, px(14.), cx)
}

/// A selectable badge in the identity editor.
fn badge_tile(id: (&'static str, usize), on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(10.))
        .rounded_full()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .map(|d| {
            if on {
                d.bg(theme::accent_soft())
                    .border_color(theme::accent())
                    .text_color(theme::text())
            } else {
                d.bg(theme::glass_fill())
                    .border_color(theme::edge_strong())
                    .text_color(theme::muted())
                    .hover(|s| s.bg(theme::hover()))
            }
        })
}

/// "Level 12".
fn tf_level(level: i64) -> SharedString {
    crate::system::i18n::tf("level_format", &[&level])
}

impl ChatPanel {
    /// The user's image badges (level, collectibles) from their newest chat message: the clicked one, else the history's.
    fn card_badges_v2(&self) -> Vec<kciktv_core::models::ChatBadgeV2> {
        let from = |l: &Arc<ChatLine>| {
            l.raw
                .as_ref()
                .and_then(|m| m.sender.as_ref())
                .map(|s| s.badges_v2().to_vec())
                .filter(|b| !b.is_empty())
        };
        if let Some(b) = self.user_card.line.as_ref().and_then(from) {
            return b;
        }
        match &self.user_card.messages {
            Load::Ready(lines) => lines.iter().rev().find_map(from).unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}
