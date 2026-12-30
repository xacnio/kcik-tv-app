//! Moderation: message actions (delete, timeout, ban, pin), chat modes, clearing, the stream's
//! title / category / mature flag, the ban list, the mod log and the activity feed.

use super::extras::CustomMode;
use super::sheets::{
    action_icon, empty_state, failed, input, input_icon, loading_rows, menu_item, section,
    section_card,
};
use super::span;
use super::{ChatLine, ChatPanel, Load, Sheet, line};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Window, div, prelude::*, px,
};
use gpui_component::input::InputState;
use gpui_component::switch::Switch;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// Timeout lengths in minutes.
const TIMEOUTS: &[i64] = &[1, 5, 60, 1440, 10080];
/// Pin lengths in seconds.
const PINS: &[i64] = &[60, 300, 1200, 3600];
/// Slow mode intervals in seconds.
const SLOW: &[i64] = &[1, 5, 10, 15, 30, 60, 120, 300];
/// Followers-only minimum follow age in minutes (0 = any).
const FOLLOW: &[i64] = &[0, 10, 30, 60, 1440, 10080];
/// Minimum account ages offered (seconds), as Kick's: an hour, 12 hours, a day, a month, 6 months.
const ACCOUNT_AGE: &[i64] = &[3600, 43_200, 86_400, MONTH, 6 * MONTH];
/// Kick's month and year (a year / 12, 365.25 days).
const MONTH: i64 = 2_629_800;
const YEAR: i64 = 31_557_600;
/// Kick's limits for the minimum account age: an hour to 3 years.
const ACCOUNT_AGE_MIN: i64 = 3600;
const ACCOUNT_AGE_MAX: i64 = 94_608_000;

/// An account age: months and years as Kick counts them, else as [`span`].
fn age_span(secs: i64) -> SharedString {
    if secs >= YEAR && secs % YEAR == 0 {
        txf!("chat_span_y", "%dy", secs / YEAR)
    } else if secs >= MONTH && secs % MONTH == 0 {
        txf!("chat_span_mo", "%dmo", secs / MONTH)
    } else {
        span(secs)
    }
}

/// A compact chip.
fn small_chip(
    id: (&'static str, usize),
    label: impl Into<SharedString>,
    on: bool,
) -> gpui::Stateful<gpui::Div> {
    widgets::chip(id, label, on)
        .h(px(28.))
        .px(px(10.))
        .text_xs()
}

impl ChatPanel {
    // ---- actions ----

    pub(super) fn set_modes(&mut self, fields: Value, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let room = &mut self.room;
        if let Some(on) = fields.get("slow_mode").and_then(Value::as_bool) {
            room.slow_mode = Some(on);
        }
        if let Some(i) = fields.get("message_interval").and_then(Value::as_i64) {
            room.message_interval = Some(i);
        }
        if let Some(on) = fields.get("followers_mode").and_then(Value::as_bool) {
            room.followers_mode = Some(on);
        }
        if let Some(m) = fields.get("following_min_duration").and_then(Value::as_i64) {
            room.following_min_duration = Some(m);
        }
        if let Some(on) = fields.get("subscribers_mode").and_then(Value::as_bool) {
            room.subscribers_mode = Some(on);
        }
        if let Some(on) = fields.get("emotes_mode").and_then(Value::as_bool) {
            room.emotes_mode = Some(on);
        }
        self.call(
            tx!("chat_settings_updated", "Chat settings updated"),
            async move { rt::api().update_chatroom(&slug, fields).await },
            cx,
        );
    }

    /// Turns the minimum account age on or off (`secs` long) via web.kick.com, as Kick's mod view does; then reads it back.
    pub(super) fn set_account_age(&mut self, on: bool, secs: i64, cx: &mut Context<Self>) {
        let Some(channel_id) = self.channel_id else {
            return;
        };
        self.extras.account_age = Some((on, secs));
        let fields = json!({ "minimum_account_age": { "enabled": on, "duration_seconds": secs } });
        self.act(
            async move { rt::api().update_chat_settings(channel_id, fields).await },
            move |panel, result, cx| {
                match result {
                    Ok(()) => {
                        panel.flash(tx!("chat_settings_updated", "Chat settings updated"), false)
                    }
                    Err(e) => panel.flash(e, true),
                }
                // Kick's own value (or the old one back, when it was refused).
                panel.refresh_chat_settings_now(cx);
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn timeout(&mut self, user: &str, minutes: i64, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let user = user.to_string();
        let ok = txf!(
            "chat_timed_out",
            "%1$s timed out for %2$s",
            user,
            span(minutes * 60)
        );
        self.call(
            ok,
            async move { rt::api().timeout_user(&slug, &user, minutes).await },
            cx,
        );
    }

    pub(super) fn ban(&mut self, user: &str, reason: Option<String>, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let user = user.to_string();
        let ok = txf!("chat_banned", "%s banned", user);
        self.call(
            ok,
            async move { rt::api().ban_user(&slug, &user, reason.as_deref()).await },
            cx,
        );
    }

    pub(super) fn unban(&mut self, user: &str, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let user = user.to_string();
        let ok = txf!("chat_unbanned", "%s unbanned", user);
        self.act(
            async move { rt::api().unban_user(&slug, &user).await },
            move |panel, result, cx| match result {
                Ok(()) => {
                    panel.flash(ok, false);
                    if panel.sheet == Some(Sheet::Bans) {
                        panel.load_bans(cx);
                    }
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    pub(super) fn delete_line(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        let Some(chatroom) = self.target.as_ref().map(|t| t.chatroom_id) else {
            return;
        };
        let id = line.id.clone();
        self.call(
            tx!("chat_message_deleted", "Message deleted"),
            async move { rt::api().delete_message(chatroom, &id).await },
            cx,
        );
    }

    fn pin(&mut self, line: &ChatLine, secs: i64, cx: &mut Context<Self>) {
        let (Some(slug), Some(raw)) = (self.slug(), line.raw.clone()) else {
            return;
        };
        self.call(
            tx!("chat_message_pinned", "Message pinned"),
            async move { rt::api().pin_message(&slug, &raw, secs).await },
            cx,
        );
    }

    pub(super) fn unpin(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.call(
            tx!("chat_message_unpinned", "Message unpinned"),
            async move { rt::api().unpin_message(&slug).await },
            cx,
        );
    }

    pub(super) fn load_stream_info(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.act(
            async move { rt::api().stream_info(&slug).await },
            |panel, result, _| match result {
                Ok(v) => {
                    let title = ["/stream_title", "/session_title", "/title"]
                        .iter()
                        .find_map(|p| v.pointer(p).and_then(Value::as_str))
                        .unwrap_or("")
                        .to_string();
                    panel.stream_title = title.clone();
                    let field = panel.forms.title.clone();
                    panel.set_input(&field, title);
                    panel.stream_language = v
                        .get("language")
                        .and_then(Value::as_str)
                        .filter(|l| !l.is_empty())
                        .map(str::to_string);
                    let category = v.get("category").filter(|c| c.is_object());
                    panel.stream_category_img = category.and_then(|c| {
                        [
                            "/banner/src",
                            "/banner/url",
                            "/banner",
                            "/thumbnail/src",
                            "/thumbnail",
                            "/src",
                        ]
                        .iter()
                        .find_map(|p| c.pointer(p).and_then(Value::as_str))
                        .filter(|u| !u.is_empty())
                        .map(str::to_string)
                    });
                    panel.stream_category = category.and_then(|c| {
                        let id = c.get("id").and_then(Value::as_i64)?;
                        Some((
                            id,
                            c.get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        ))
                    });
                    panel.stream_mature = v.get("is_mature").and_then(Value::as_bool);
                }
                Err(e) => log::warn!("stream info: {e}"),
            },
            cx,
        );
    }

    fn save_stream_info(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let title = self.forms.title.read(cx).value().trim().to_string();
        let category = self.stream_category.as_ref().map(|(id, _)| *id);
        let mature = self.stream_mature;
        let language = self.stream_language.clone();
        if !title.is_empty() {
            self.stream_title = title.clone();
        }
        self.call(
            tx!("chat_stream_saved", "Stream info saved"),
            async move {
                rt::api()
                    .update_stream_info(
                        &slug,
                        (!title.is_empty()).then_some(title.as_str()),
                        category,
                        mature,
                        language.as_deref(),
                    )
                    .await
            },
            cx,
        );
    }

    /// The most watched categories, once (the stream editor lists them until something is searched).
    pub(super) fn load_top_categories(&mut self, cx: &mut Context<Self>) {
        if !self.category_top.is_empty() {
            return;
        }
        let fetch = rt::spawn(async move { rt::api().subcategories(24, 1).await });
        cx.spawn(async move |this, cx| {
            let Some(Ok(page)) = fetch.await else { return };
            let _ = this.update(cx, |panel, cx| {
                panel.category_top = page
                    .data
                    .iter()
                    .map(|c| (c.id, c.name.clone(), c.banner_url().map(str::to_string)))
                    .collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Searches categories for what's typed in the category field (after a short pause).
    pub(super) fn search_categories(&mut self, cx: &mut Context<Self>) {
        let query = self.forms.category.read(cx).value().trim().to_string();
        self.search_category_query(query, cx);
    }

    pub(super) fn search_category_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.category_search += 1;
        let ticket = self.category_search;
        if query.len() < 2 {
            self.category_hits.clear();
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let current = this
                .update(cx, |panel, _| panel.category_search == ticket)
                .unwrap_or(false);
            if !current {
                return;
            }
            let found = rt::spawn(async move { rt::api().search_categories(&query).await }).await;
            let _ = this.update(cx, |panel, cx| {
                if panel.category_search != ticket {
                    return;
                }
                if let Some(Ok(result)) = found {
                    panel.category_hits = result
                        .hits
                        .iter()
                        .filter_map(|h| h.document.as_ref())
                        .filter_map(|d| {
                            let id = d
                                .category_id
                                .or_else(|| d.id.as_deref().and_then(|i| i.parse().ok()))?;
                            Some((id, d.name.clone().unwrap_or_default(), d.src.clone()))
                        })
                        .take(8)
                        .collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_bans(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.bans = Load::Loading;
        self.act(
            async move { rt::api().bans(&slug).await },
            |panel, result, _| panel.bans = super::sheets::load_state(result),
            cx,
        );
    }

    pub(super) fn load_modlog(&mut self, cx: &mut Context<Self>) {
        let Some(chatroom) = self.target.as_ref().map(|t| t.chatroom_id) else {
            return;
        };
        self.modlog = Load::Loading;
        // From now on new entries come in live (moderators get the channel token).
        if let Some(client) = &self.client {
            client.subscribe_to_private_chatroom(chatroom);
        }
        self.act(
            async move { rt::api().chatroom_events(chatroom).await },
            |panel, result, _| panel.modlog = super::sheets::load_state(result),
            cx,
        );
    }

    pub(super) fn load_activity(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.activity = Load::Loading;
        if let (Some(client), Some(id)) = (&self.client, self.channel_id) {
            client.subscribe_to_private_channel(id);
        }
        self.act(
            async move { rt::api().channel_events(&slug).await },
            |panel, result, _| panel.activity = super::sheets::load_state(result),
            cx,
        );
    }

    // ---- sheets ----

    /// Timeout chips, a custom length, and ban (with a reason) for `user`.
    pub(super) fn punish_controls(
        &mut self,
        user: &str,
        banned: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(section(tx!("chat_timeout", "Timeout")).child(self.timeout_controls(user, cx)))
            .child(section(tx!("chat_ban_section", "Ban")).child(self.ban_controls(user, banned, cx)))
    }

    /// The timeout lengths, and a custom one in minutes.
    pub(super) fn timeout_controls(&mut self, user: &str, cx: &mut Context<Self>) -> gpui::Div {
        let mut chips = div().flex().flex_wrap().items_center().gap(px(6.));
        for (i, minutes) in TIMEOUTS.iter().enumerate() {
            let (minutes, u) = (*minutes, user.to_string());
            chips = chips.child(small_chip(("to", i), span(minutes * 60), false).on_click(
                cx.listener(move |panel, _: &ClickEvent, _, cx| panel.timeout(&u, minutes, cx)),
            ));
        }
        let u = user.to_string();
        let custom = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .w(px(110.))
                    .child(input_icon(&self.forms.timeout, "timer", 30.)),
            )
            .child(
                action_icon(
                    "to-custom",
                    "timer",
                    tx!("chat_timeout_minutes", "Timeout (min)"),
                )
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    match panel.forms.timeout.read(cx).value().trim().parse::<i64>() {
                        Ok(m) if m > 0 => panel.timeout(&u, m, cx),
                        _ => {
                            panel.flash(tx!("chat_enter_minutes", "Enter the minutes first"), true)
                        }
                    }
                })),
            );
        div().flex().flex_col().gap(px(theme::S2)).child(chips).child(custom)
    }

    /// A reason and Ban (Unban when `banned`), the cross-ban, and the confirm question.
    pub(super) fn ban_controls(
        &mut self,
        user: &str,
        banned: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let u = user.to_string();
        let mut ban = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(input(&self.forms.ban_reason, 30.)),
            )
            .child(
                widgets::danger_button("ban", Some("ban"), tx!("chat_ban", "Ban"))
                    .h(px(30.))
                    .px(px(10.))
                    .text_xs()
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        let reason = panel.forms.ban_reason.read(cx).value().trim().to_string();
                        let reason = (!reason.is_empty()).then_some(reason);
                        let who = u.clone();
                        panel.ask_confirm(
                            format!("ban:{u}"),
                            txf!(
                                "mod_ban_confirm_msg",
                                "Are you sure you want to permanently ban %s?",
                                u
                            ),
                            tx!("mod_ban_confirm_title", "Ban User"),
                            true,
                            move |p, cx| p.ban(&who, reason.clone(), cx),
                            cx,
                        );
                    })),
            );
        // The same ban in every channel the viewer moderates.
        let u = user.to_string();
        // How many channels it would reach, once Kick's list is in.
        crate::chat::crossban::ensure_fresh();
        let list = crate::chat::crossban::channels();
        let xban_label = if list.is_empty() {
            tx!("xban_title", "Cross-ban")
        } else {
            let origin = self.slug().unwrap_or_default();
            let n = list.len() + usize::from(!list.iter().any(|c| c.slug.eq_ignore_ascii_case(&origin)));
            txf!("xban_with_count", "Cross-ban (ban in %d channels)", n)
        };
        // Its own line: the reason field above keeps its width.
        let xban = action_icon("xban", "shield-ban", xban_label)
            .w_full()
            .justify_center()
            .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                panel.open_cross_ban(&u, window, cx)
            }));
        if banned {
            let u = user.to_string();
            ban = ban.child(
                action_icon("unban", "user-check", tx!("chat_unban", "Unban"))
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| panel.unban(&u, cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(ban)
            .child(xban)
            .children(self.confirm_row(&format!("ban:{user}"), cx))
    }

    /// The custom length field (made once a window is at hand).
    pub(super) fn ensure_custom_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extras.custom_input.is_none() {
            self.extras.custom_input =
                Some(cx.new(|cx| InputState::new(window, cx).placeholder("5")));
        }
    }

    /// Opens the custom length editor for slow mode (s) or followers-only (min), filled in the biggest unit that fits.
    fn open_custom(&mut self, mode: CustomMode, cx: &mut Context<Self>) {
        if self.extras.custom == Some(mode) {
            self.extras.custom = None;
            cx.notify();
            return;
        }
        let (value, unit) = match mode {
            CustomMode::Slow => {
                let s = self.room.message_interval.filter(|i| *i > 0).unwrap_or(5);
                if s >= 60 && s % 60 == 0 {
                    (s / 60, 1)
                } else {
                    (s, 0)
                }
            }
            CustomMode::Follow => {
                let m = self.room.following_min_duration.unwrap_or(0).max(0);
                if m >= 1440 && m % 1440 == 0 {
                    (m / 1440, 2)
                } else if m >= 60 && m % 60 == 0 {
                    (m / 60, 1)
                } else {
                    (m, 0)
                }
            }
            CustomMode::AccountAge => {
                let secs = self
                    .extras
                    .account_age
                    .map(|(_, s)| s)
                    .filter(|s| *s >= ACCOUNT_AGE_MIN)
                    .unwrap_or(86_400);
                custom_units(mode)
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, (_, u))| secs % u == 0)
                    .map(|(i, (_, u))| (secs / u, i))
                    .unwrap_or((secs / 3600, 0))
            }
        };
        self.extras.custom = Some(mode);
        self.extras.custom_unit = unit;
        if let Some(field) = self.extras.custom_input.clone() {
            self.set_input(&field, value.to_string());
        }
        cx.notify();
    }

    /// Checks and applies the custom length (slow mode 1–300 s, followers-only up to a year).
    fn apply_custom(&mut self, cx: &mut Context<Self>) {
        let (Some(mode), Some(field)) = (self.extras.custom, self.extras.custom_input.clone())
        else {
            return;
        };
        let Ok(value) = field.read(cx).value().trim().parse::<i64>() else {
            self.flash(
                tx!("mod_error_invalid_input", "Please enter a valid number."),
                true,
            );
            cx.notify();
            return;
        };
        let units = custom_units(mode);
        let total =
            value.saturating_mul(units.get(self.extras.custom_unit).map(|u| u.1).unwrap_or(1));
        match mode {
            CustomMode::Slow if !(1..=300).contains(&total) => {
                self.flash(
                    tx!(
                        "mod_error_slow_mode_limit",
                        "Slow mode duration must be between 1 and 300 seconds."
                    ),
                    true,
                );
            }
            CustomMode::Follow if !(0..=525_960).contains(&total) => {
                self.flash(
                    tx!(
                        "mod_error_followers_limit",
                        "Followers duration limit exceeded (maximum 1 year)."
                    ),
                    true,
                );
            }
            CustomMode::AccountAge if !(ACCOUNT_AGE_MIN..=ACCOUNT_AGE_MAX).contains(&total) => {
                self.flash(
                    tx!(
                        "mod_error_account_age_limit",
                        "Account age must be between 1 hour and 3 years."
                    ),
                    true,
                );
            }
            CustomMode::AccountAge => {
                self.extras.custom = None;
                self.set_account_age(true, total, cx);
            }
            CustomMode::Slow => {
                self.extras.custom = None;
                self.set_modes(json!({ "slow_mode": true, "message_interval": total }), cx);
            }
            CustomMode::Follow => {
                self.extras.custom = None;
                self.set_modes(
                    json!({ "followers_mode": true, "following_min_duration": total }),
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// The custom length editor: a number, its unit, and Apply.
    fn custom_editor(&self, mode: CustomMode, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.extras.custom != Some(mode) {
            return None;
        }
        let field = self.extras.custom_input.clone()?;
        let mut units = div().flex().items_center().gap(px(4.));
        for (i, (label, _)) in custom_units(mode).into_iter().enumerate() {
            units = units.child(
                small_chip(("custom-unit", i), label, self.extras.custom_unit == i).on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.extras.custom_unit = i;
                        cx.notify();
                    }),
                ),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(theme::S2))
                .rounded(px(theme::R_SM))
                .bg(theme::ink(0.06))
                .border_1()
                .border_color(theme::edge())
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::muted())
                        .child(match mode {
                            CustomMode::Slow => tx!("mod_slow_mode_title", "Slow Mode Duration"),
                            CustomMode::Follow => {
                                tx!("mod_followers_mode_title", "Minimum Follow Time")
                            }
                            CustomMode::AccountAge => {
                                tx!("mod_account_age_title", "Minimum Account Age")
                            }
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .child(div().w(px(84.)).child(input_icon(&field, "timer", 30.)))
                        .child(units)
                        .child(
                            widgets::primary_button_icon(
                                "custom-apply",
                                Some("check"),
                                tx!("chat_apply", "Apply"),
                            )
                            .h(px(30.))
                            .px(px(10.))
                            .text_xs()
                            .on_click(
                                cx.listener(|panel, _: &ClickEvent, _, cx| panel.apply_custom(cx)),
                            ),
                        )
                        .child(
                            widgets::button_icon("custom-cancel", None, tx!("cancel", "Cancel"))
                                .h(px(30.))
                                .px(px(10.))
                                .text_xs()
                                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                    panel.extras.custom = None;
                                    cx.notify();
                                })),
                        ),
                ),
        )
    }

    pub(super) fn message_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.action_line.clone() else {
            return empty_state("message-square-off", tx!("chat_no_message", "No message"));
        };
        let mut col = div().flex().flex_col().gap(px(theme::S3));
        col = col.child(
            div()
                .p(px(theme::S3))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .child(self.line_body(&line, cx)),
        );
        let mut basic = div().flex().flex_wrap().gap(px(6.));
        if session::signed_in() {
            let l = line.clone();
            basic = basic.child(
                action_icon("msg-reply", "reply", tx!("chat_reply", "Reply")).on_click(
                    cx.listener(move |panel, _: &ClickEvent, window, cx| {
                        panel.start_reply_to(&l, window, cx)
                    }),
                ),
            );
            let name = line.name.clone();
            basic = basic.child(
                action_icon("msg-mention", "at-sign", tx!("chat_mention", "Mention")).on_click(
                    cx.listener(move |panel, _: &ClickEvent, window, cx| {
                        panel.sheet = None;
                        panel.insert_text(&format!("@{name} "), window, cx);
                    }),
                ),
            );
        }
        let l = line.clone();
        basic = basic.child(
            action_icon("msg-copy", "copy", tx!("chat_copy_text", "Copy text"))
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| panel.copy_line(&l, cx))),
        );
        let l = line.clone();
        basic = basic.child(
            action_icon(
                "msg-user",
                "circle-user",
                tx!("chat_user_card", "User card"),
            )
            .on_click(
                cx.listener(move |panel, _: &ClickEvent, _, cx| panel.open_user_from_line(&l, cx)),
            ),
        );
        col = col.child(basic);
        if self.can_moderate() && !line.notice {
            let mut m = section_card("shield", tx!("chat_moderate", "Moderate"));
            let l: Arc<ChatLine> = line.clone();
            let delete_key = format!("delete:{}", line.id);
            m = m
                .child(
                    div().flex().child(
                        widgets::danger_button(
                            "msg-delete",
                            Some("trash-2"),
                            tx!("chat_delete_message", "Delete message"),
                        )
                        .h(px(30.))
                        .px(px(10.))
                        .text_xs()
                        .on_click(cx.listener(
                            move |panel, _: &ClickEvent, _, cx| {
                                let l = l.clone();
                                panel.ask_confirm(
                                    format!("delete:{}", l.id),
                                    tx!(
                                        "delete_message_confirm_msg",
                                        "Are you sure you want to delete this message?"
                                    ),
                                    tx!("delete", "Delete"),
                                    true,
                                    move |p, cx| p.delete_line(&l, cx),
                                    cx,
                                );
                            },
                        )),
                    ),
                )
                .children(self.confirm_row(&delete_key, cx));
            let mut pins = div().flex().flex_wrap().items_center().gap(px(6.));
            for (i, secs) in PINS.iter().enumerate() {
                let (secs, l) = (*secs, line.clone());
                let on = self.confirm_open(&format!("pin:{}:{secs}", line.id));
                pins = pins.child(small_chip(("pin", i), span(secs), on).on_click(cx.listener(
                    move |panel, _: &ClickEvent, _, cx| {
                        let l = l.clone();
                        let message = format!(
                            "{} ({})",
                            tx!(
                                "mod_pin_confirm_msg",
                                "Are you sure you want to pin this message?"
                            ),
                            span(secs)
                        );
                        panel.ask_confirm(
                            format!("pin:{}:{secs}", l.id),
                            message,
                            tx!("mod_pin_confirm_title", "Pin Message"),
                            false,
                            move |p, cx| p.pin(&l, secs, cx),
                            cx,
                        );
                    },
                )));
            }
            if self.pinned.as_ref().is_some_and(|p| p.id == line.id) {
                pins = pins.child(
                    small_chip(("unpin", 0), tx!("chat_unpin", "Unpin"), false)
                        .child(ui::icon("pin-off", 12.).text_color(theme::muted()))
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.ask_confirm(
                                "unpin",
                                tx!(
                                    "unpin_message",
                                    "Are you sure you want to remove this pinned message?"
                                ),
                                tx!("unpin_title", "Remove Pin"),
                                true,
                                |p, cx| p.unpin(cx),
                                cx,
                            )
                        })),
                );
            }
            let name = line.name.to_string();
            let mut pin_rows: Vec<AnyElement> = Vec::new();
            for secs in PINS {
                pin_rows.extend(self.confirm_row(&format!("pin:{}:{secs}", line.id), cx));
            }
            pin_rows.extend(self.confirm_row("unpin", cx));
            m = m
                .child(
                    section(tx!("chat_pin_for", "Pin for"))
                        .child(pins)
                        .children(pin_rows),
                )
                .child(self.punish_controls(&name, false, cx));
            col = col.child(m);
        }
        col.into_any_element()
    }

    /// The chat modes' switches and lengths, and clearing the chat.
    pub(super) fn chat_modes_body(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let room = self.room.clone();

        // Chat modes: a row each, the length picked from a menu.
        let slow_on = room.slow_mode == Some(true);
        let interval = room.message_interval.unwrap_or(0);
        let follow_on = room.followers_mode == Some(true);
        let min = room.following_min_duration.unwrap_or(0);
        let panel = cx.weak_entity();
        let slow = {
            let panel = panel.clone();
            let label = if interval > 0 {
                span(interval)
            } else {
                span(5)
            };
            super::sheets::picker("slow-len", None, label, move |mut menu, _, _| {
                for secs in SLOW.iter().copied() {
                    let panel = panel.clone();
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::new(span(secs))
                            .checked(slow_on && interval == secs)
                            .on_click(move |_, _, cx| {
                                let _ = panel.update(cx, |p, cx| {
                                    p.set_modes(
                                        json!({ "slow_mode": true, "message_interval": secs }),
                                        cx,
                                    )
                                });
                            }),
                    );
                }
                let panel = panel.clone();
                menu.separator().item(
                    gpui_component::menu::PopupMenuItem::new(tx!("chat_custom", "Custom"))
                        .checked(slow_on && !SLOW.contains(&interval))
                        .on_click(move |_, _, cx| {
                            let _ = panel.update(cx, |p, cx| p.open_custom(CustomMode::Slow, cx));
                        }),
                )
            })
        };
        let follow = {
            let panel = panel.clone();
            let label = if min == 0 {
                tx!("chat_any", "Any")
            } else {
                span(min * 60)
            };
            super::sheets::picker("follow-len", None, label, move |mut menu, _, _| {
                for minutes in FOLLOW.iter().copied() {
                    let panel = panel.clone();
                    let label = if minutes == 0 {
                        tx!("chat_any", "Any")
                    } else {
                        span(minutes * 60)
                    };
                    menu = menu.item(gpui_component::menu::PopupMenuItem::new(label).checked(follow_on && min == minutes).on_click(move |_, _, cx| {
                        let _ = panel.update(cx, |p, cx| p.set_modes(json!({ "followers_mode": true, "following_min_duration": minutes }), cx));
                    }));
                }
                let panel = panel.clone();
                menu.separator().item(
                    gpui_component::menu::PopupMenuItem::new(tx!("chat_custom", "Custom"))
                        .checked(follow_on && !FOLLOW.contains(&min))
                        .on_click(move |_, _, cx| {
                            let _ = panel.update(cx, |p, cx| p.open_custom(CustomMode::Follow, cx));
                        }),
                )
            })
        };
        let age = {
            let panel = panel.clone();
            let (age_on, age_secs) = self.extras.account_age.unwrap_or((false, 0));
            let label = if age_secs >= ACCOUNT_AGE_MIN {
                age_span(age_secs)
            } else {
                age_span(86_400)
            };
            super::sheets::picker("age-len", None, label, move |mut menu, _, _| {
                for secs in ACCOUNT_AGE.iter().copied() {
                    let panel = panel.clone();
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::new(age_span(secs))
                            .checked(age_on && age_secs == secs)
                            .on_click(move |_, _, cx| {
                                let _ = panel.update(cx, |p, cx| p.set_account_age(true, secs, cx));
                            }),
                    );
                }
                let panel = panel.clone();
                menu.separator().item(
                    gpui_component::menu::PopupMenuItem::new(tx!("chat_custom", "Custom"))
                        .checked(age_on && !ACCOUNT_AGE.contains(&age_secs))
                        .on_click(move |_, _, cx| {
                            let _ =
                                panel.update(cx, |p, cx| p.open_custom(CustomMode::AccountAge, cx));
                        }),
                )
            })
        };
        let age_on = self.extras.account_age.is_some_and(|(on, _)| on);
        let age_editor = self.custom_editor(CustomMode::AccountAge, cx);
        let slow_editor = self.custom_editor(CustomMode::Slow, cx);
        let follow_editor = self.custom_editor(CustomMode::Follow, cx);
        // As Kick's: who can chat, then how.
        let access =
            section(tx!("mod_chat_access", "Chat access"))
                .child(mode_row(
                    "user-round-check",
                    tx!("mod_account_age", "Account age"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(age)
                        .child(
                            Switch::new("mode-age")
                                .checked(age_on)
                                .on_click(cx.listener(|panel, on: &bool, _, cx| {
                                    let secs = panel
                                        .extras
                                        .account_age
                                        .map(|(_, s)| s)
                                        .filter(|s| *s >= ACCOUNT_AGE_MIN)
                                        .unwrap_or(86_400);
                                    panel.set_account_age(*on, secs, cx)
                                })),
                        ),
                ))
                .children(age_editor)
                .child(mode_row(
                    "heart",
                    tx!("chat_followers_only", "Followers only"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(follow)
                        .child(Switch::new("mode-follow").checked(follow_on).on_click(
                            cx.listener(|panel, on: &bool, _, cx| {
                                let min = panel.room.following_min_duration.unwrap_or(0);
                                panel.set_modes(
                                    json!({ "followers_mode": *on, "following_min_duration": min }),
                                    cx,
                                )
                            }),
                        )),
                ))
                .children(follow_editor)
                .child(mode_row(
                    "star",
                    tx!("chat_subs_only", "Subscribers only"),
                    Switch::new("mode-subs")
                        .checked(room.subscribers_mode == Some(true))
                        .on_click(cx.listener(|panel, on: &bool, _, cx| {
                            panel.set_modes(json!({ "subscribers_mode": *on }), cx)
                        })),
                ));
        let options = section(tx!("mod_chat_options", "Chat options"))
            .child(mode_row(
                "timer",
                tx!("chat_slow_mode", "Slow mode"),
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(slow)
                    .child(
                        Switch::new("mode-slow")
                            .checked(slow_on)
                            .on_click(cx.listener(|panel, on: &bool, _, cx| {
                                let interval =
                                    panel.room.message_interval.filter(|i| *i > 0).unwrap_or(5);
                                panel.set_modes(
                                    json!({ "slow_mode": *on, "message_interval": interval }),
                                    cx,
                                )
                            })),
                    ),
            ))
            .children(slow_editor)
            .child(mode_row(
                "smile",
                tx!("chat_emotes_only", "Emotes only"),
                Switch::new("mode-emotes")
                    .checked(room.emotes_mode == Some(true))
                    .on_click(cx.listener(|panel, on: &bool, _, cx| {
                        panel.set_modes(json!({ "emotes_mode": *on }), cx)
                    })),
            ))
            .children(self.chat_option_rows(cx));
        let modes = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(access)
            .child(options);
        modes
    }

    /// "Clear chat": a row of the tools list (in red: it can't be undone).
    fn clear_chat_item(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div()
            .id("mod-clear")
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .h(px(38.))
            .rounded(px(theme::R_MD))
            .text_sm()
            .text_color(theme::danger())
            .cursor_pointer()
            .hover(|s| s.bg(theme::alpha(0xef4444, 0.10)))
            .child(ui::icon("trash-2", 16.).text_color(theme::danger()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(tx!("chat_clear_chat", "Clear chat")),
            )
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                let Some(slug) = panel.slug() else { return };
                panel.call(
                    tx!("chat_cleared_ok", "Chat cleared"),
                    async move { rt::api().clear_chat(&slug).await },
                    cx,
                );
            }))
    }

    /// The stream's title, category and language; edited in [`stream_editor`](super::stream_editor), here when `edit_here`.
    pub(super) fn stream_info_section(
        &mut self,
        edit_here: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let title: SharedString = if self.stream_title.is_empty() {
            "–".into()
        } else {
            self.stream_title.clone().into()
        };
        let category = self
            .stream_category
            .as_ref()
            .map(|(_, n)| SharedString::from(n.clone()));
        let picture = self
            .stream_category_img
            .clone()
            .and_then(|u| crate::ui::images::get(&u, cx));
        // Compact: the title, then one line with the category, language and mature flag (the widget's frame pads it).
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(theme::S2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .child(title),
                    )
                    .when(edit_here, |d| {
                        d.child(
                            super::glass_button(
                                "stream-edit-here",
                                "pencil",
                                tx!("mod_edit", "Edit"),
                                false,
                            )
                            .on_click(cx.listener(
                                |panel, _: &ClickEvent, _, cx| {
                                    panel.load_top_categories(cx);
                                    super::stream_editor::open(cx.entity(), cx)
                                },
                            )),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(
                        // The category's box art (2:3), or its place.
                        div()
                            .flex_none()
                            .w(px(18.))
                            .h(px(24.))
                            .rounded(px(3.))
                            .overflow_hidden()
                            .bg(theme::ink(0.06))
                            .children(picture.map(|image| {
                                gpui::img(image)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(theme::muted())
                            .truncate()
                            .child(category.unwrap_or_else(|| "–".into())),
                    ),
            )
            // The language and the mature flag, named, as in the editor.
            .child(info_row(
                "languages",
                tx!("mod_stream_language", "Language"),
                widgets::soft_pill(
                    None,
                    self.stream_language.clone().unwrap_or_else(|| "–".into()),
                )
                .into_any_element(),
            ))
            .child(info_row(
                "triangle-alert",
                tx!("chat_mature", "Mature content"),
                match self.stream_mature {
                    Some(true) => {
                        widgets::soft_pill(Some("triangle-alert"), "18+").into_any_element()
                    }
                    Some(false) => widgets::soft_pill(None, tx!("no", "No")).into_any_element(),
                    None => widgets::soft_pill(None, "–").into_any_element(),
                },
            ))
    }

    /// The stream editor's window (see [`stream_editor`](super::stream_editor)): its fields, then cancel / save.
    pub(super) fn stream_editor_card(
        &mut self,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let field = |label: SharedString, child: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(format!("{label}*"))),
                )
                .child(child)
        };
        // The category chosen (its picture and name): a click opens the category window over the editor.
        let picture = self
            .stream_category_img
            .clone()
            .and_then(|u| crate::ui::images::get(&u, cx));
        let current: SharedString = self
            .stream_category
            .as_ref()
            .map(|(_, n)| SharedString::from(n.clone()))
            .unwrap_or_else(|| "–".into());
        let category = div()
            .id("stream-cat-current")
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(52.))
            .px(px(10.))
            .rounded(px(theme::R_MD))
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            .cursor_pointer()
            .hover(|s| s.border_color(theme::ink(0.22)))
            .child(
                div()
                    .flex_none()
                    .w(px(28.))
                    .h(px(38.))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .bg(theme::ink(0.06))
                    .children(picture.map(|image| {
                        gpui::img(image)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover)
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(current),
            )
            .child(ui::icon("chevron-down", 16.).text_color(theme::dim()))
            .on_click(cx.listener(|panel, _: &ClickEvent, window, cx| {
                panel.load_top_categories(cx);
                panel.category_picking = true;
                let search = panel.forms.category.clone();
                panel.set_input(&search, String::new());
                panel.category_hits.clear();
                search.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
                cx.refresh_windows();
            }));
        // The language, from Kick's list (as Kick names them).
        let panel = cx.weak_entity();
        let language = self.stream_language.clone();
        let label: SharedString = language.clone().unwrap_or_else(|| "–".into()).into();
        let languages = super::sheets::picker(
            "stream-language",
            Some("languages"),
            label,
            move |mut menu, _, _| {
                for name in LANGUAGES {
                    let panel = panel.clone();
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::new(*name)
                            .checked(language.as_deref() == Some(*name))
                            .on_click(move |_, _, cx| {
                                let _ = panel.update(cx, |p, cx| {
                                    p.stream_language = Some(name.to_string());
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            },
        );
        div()
            .id("stream-editor-card")
            .flex()
            .flex_col()
            .gap(px(theme::S4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(tx!("mod_edit_stream_info", "Edit stream info")),
                    )
                    .child(
                        super::glass_button("stream-editor-close", "x", t_cancel(), false)
                            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.cancel_stream_edit(cx)
                            })),
                    ),
            )
            .child(field(
                tx!("chat_title_label", "Title"),
                input(&self.forms.title, 40.).into_any_element(),
            ))
            .child(field(
                tx!("chat_category", "Category"),
                category.into_any_element(),
            ))
            .child(field(
                tx!("mod_stream_language", "Language"),
                div().flex().child(languages).into_any_element(),
            ))
            .child(
                mode_row(
                    "triangle-alert",
                    tx!("chat_mature", "Mature content"),
                    Switch::new("stream-mature")
                        .checked(self.stream_mature == Some(true))
                        .on_click(cx.listener(|panel, on: &bool, _, cx| {
                            panel.stream_mature = Some(*on);
                            cx.notify();
                        })),
                )
                .px(px(0.)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(theme::S3))
                    .pt(px(theme::S1))
                    .child(
                        widgets::button("stream-editor-cancel", t_cancel())
                            .flex_1()
                            .justify_center()
                            .h(px(40.))
                            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.cancel_stream_edit(cx)
                            })),
                    )
                    .child(
                        widgets::primary_button("stream-editor-save", tx!("save", "Save"))
                            .flex_1()
                            .justify_center()
                            .h(px(40.))
                            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.save_stream_info(cx);
                                super::stream_editor::close(cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    /// The stream editor's category window: a search, else the most watched; choosing one sets it and closes.
    pub(super) fn category_picker_card(
        &mut self,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let searching = !self.forms.category.read(cx).value().trim().is_empty();
        let list = if searching {
            self.category_hits.clone()
        } else {
            self.category_top.clone()
        };
        let chosen = self.stream_category.as_ref().map(|(id, _)| *id);
        let mut hits = div()
            .id("stream-cat-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(420.))
            .overflow_y_scroll();
        for (i, (id, name, src)) in list.into_iter().enumerate() {
            let art = src.as_deref().and_then(|u| crate::ui::images::get(u, cx));
            let on = chosen == Some(id);
            hits = hits.child(
                div()
                    .id(("stream-cat-hit", i))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(48.))
                    .px(px(8.))
                    .rounded(px(theme::R_SM))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::hover()))
                    .hover(|s| s.bg(theme::hover()))
                    .child(
                        div()
                            .flex_none()
                            .w(px(30.))
                            .h(px(40.))
                            .rounded(px(3.))
                            .overflow_hidden()
                            .bg(theme::ink(0.06))
                            .children(art.map(|image| {
                                gpui::img(image)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(name.clone()),
                    )
                    .when(on, |d| {
                        d.child(ui::icon("check", 16.).text_color(theme::accent()))
                    })
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        panel.stream_category = Some((id, name.clone()));
                        panel.stream_category_img = src.clone();
                        panel.close_category_picker(cx);
                    })),
            );
        }
        let empty = searching && self.category_hits.is_empty();
        div()
            .id("stream-cat-picker")
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(tx!("chat_category", "Category")),
                    )
                    .child(
                        super::glass_button("stream-cat-close", "x", t_cancel(), false).on_click(
                            cx.listener(|panel, _: &ClickEvent, _, cx| {
                                panel.close_category_picker(cx)
                            }),
                        ),
                    ),
            )
            .child(input_icon(&self.forms.category, "search", 38.))
            .when(!searching && !self.category_top.is_empty(), |d| {
                d.child(widgets::caps_label(tx!(
                    "popular_categories_label",
                    "Popular categories"
                )))
            })
            .when(empty, |d| {
                d.child(
                    div()
                        .py(px(theme::S4))
                        .text_sm()
                        .text_color(theme::dim())
                        .text_center()
                        .child(tx!("no_results_found", "No results found")),
                )
            })
            .child(hits)
    }

    /// Closes the category window (back to the editor), its search cleared.
    pub(super) fn close_category_picker(&mut self, cx: &mut Context<Self>) {
        self.category_picking = false;
        self.category_hits.clear();
        let search = self.forms.category.clone();
        self.set_input(&search, String::new());
        cx.notify();
        cx.refresh_windows();
    }

    /// The editor closed without saving: its fields go back to the stream as saved.
    pub(super) fn cancel_stream_edit(&mut self, cx: &mut Context<Self>) {
        super::stream_editor::close(cx);
        self.category_hits.clear();
        self.category_picking = false;
        self.load_stream_info(cx);
        cx.notify();
    }

    /// The mod view's channel actions: the chat modes, then polls, predictions and the ban list.
    pub(super) fn channel_actions_section(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        // As Kick's: the viewer count, polls and predictions, raid and goals; then the ban list and clearing.
        let mut extra = self.channel_option_rows(cx).into_iter();
        let view_count = extra.next();
        let mut tools = div().flex().flex_col().gap(px(2.)).children(view_count);
        for (i, (icon, label, sheet)) in [
            ("vote", tx!("chat_new_poll", "New poll"), Sheet::CreatePoll),
            (
                "trophy",
                tx!("chat_new_prediction", "New prediction"),
                Sheet::CreatePrediction,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            tools = tools.child(menu_item(("mod-action", i), icon, label, 0).on_click(
                cx.listener(move |panel, _: &ClickEvent, _, cx| panel.open_sheet(sheet, cx)),
            ));
        }
        tools = tools.children(extra).child(
            menu_item(
                ("mod-action", 9usize),
                "ban",
                tx!("chat_banned_users", "Banned users"),
                0,
            )
            .on_click(
                cx.listener(|panel, _: &ClickEvent, _, cx| panel.open_sheet(Sheet::Bans, cx)),
            ),
        );
        let tools = tools
            .child(self.unban_item(("mod-action", 10usize), cx))
            .child(self.clear_chat_item(cx));
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(self.chat_modes_body(cx))
            .child(section(tx!("chat_channel_options", "Channel options")).child(tools))
    }

    pub(super) fn mod_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().flex().flex_col().gap(px(theme::S3));
        col = col.child(
            section_card("message-square", tx!("chat_modes", "Chat modes"))
                .child(self.chat_modes_body(cx)),
        );
        col = col.child(
            section_card("tv", tx!("chat_stream", "Stream"))
                .child(self.stream_info_section(true, cx)),
        );

        let mut tools = section_card("settings-2", tx!("chat_tools", "Tools")).gap(px(2.));
        for (i, (icon, label, sheet)) in [
            ("ban", tx!("chat_banned_users", "Banned users"), Sheet::Bans),
            ("history", tx!("chat_mod_log", "Mod log"), Sheet::ModLog),
            (
                "activity",
                tx!("chat_activity_feed", "Activity feed"),
                Sheet::Activity,
            ),
            (
                "inbox",
                tx!("chat_reward_queue", "Reward queue"),
                Sheet::Queue,
            ),
            ("vote", tx!("chat_new_poll", "New poll"), Sheet::CreatePoll),
            (
                "trophy",
                tx!("chat_new_prediction", "New prediction"),
                Sheet::CreatePrediction,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let count = if sheet == Sheet::Queue {
                self.extras.queue.total.unwrap_or(0).max(0) as usize
            } else {
                0
            };
            tools = tools.child(menu_item(("mod-tool", i), icon, label, count).on_click(
                cx.listener(move |panel, _: &ClickEvent, _, cx| panel.open_sheet(sheet, cx)),
            ));
        }
        let extra = self.channel_option_rows(cx);
        let unban = self.unban_item(("mod-tool", 90usize), cx);
        col.child(tools.child(unban).children(extra).child(self.clear_chat_item(cx)))
            .into_any_element()
    }

    /// The unban requests' entry (with how many wait): opens their window.
    fn unban_item(&mut self, id: (&'static str, usize), cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let count = self.unban.total.unwrap_or(0).max(0) as usize;
        menu_item(id, "user-check", tx!("unban_requests", "Unban requests"), count)
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.open_unban_requests(cx)))
    }

    pub(super) fn bans_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let items = match &self.bans {
            Load::Ready(items) => items,
            Load::Failed(e) => return failed(e.clone()),
            _ => return loading_rows("bans-load", 5),
        };
        if items.is_empty() {
            return empty_state(
                "shield-check",
                tx!("chat_nobody_banned", "Nobody is banned."),
            );
        }
        // Long lists (thousands on big channels) are searched and drawn a page at a time.
        let query = self
            .forms
            .bans_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let matching: Vec<&super::BanItem> = items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item
                        .banned_user
                        .as_ref()
                        .and_then(|u| u.username.as_deref())
                        .is_some_and(|n| n.to_lowercase().contains(&query))
            })
            .collect();
        let total = matching.len();
        let limit = self.bans_limit;
        let mut col = div().flex().flex_col().gap(px(2.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .pb(px(theme::S2))
                .child(
                    div()
                        .flex_1()
                        .child(input_icon(&self.forms.bans_search, "search", 32.)),
                ),
        );
        if total == 0 {
            return col
                .child(empty_state(
                    "search-x",
                    tx!("no_results_found", "No results found"),
                ))
                .into_any_element();
        }
        for (i, item) in matching.into_iter().take(limit).enumerate() {
            let name = item
                .banned_user
                .as_ref()
                .and_then(|u| u.username.clone())
                .unwrap_or_default();
            let by = item
                .banned_by
                .as_ref()
                .and_then(|u| u.username.clone())
                .unwrap_or_default();
            let details = item.details.clone().unwrap_or_default();
            let (icon, until): (&str, SharedString) = if details.permanent {
                ("ban", tx!("chat_permanent", "Permanent"))
            } else {
                (
                    "timer",
                    details
                        .expires_at
                        .as_deref()
                        .and_then(kciktv_core::format::parse_iso_millis)
                        .map(|t| {
                            txf!(
                                "chat_until",
                                "Until %s",
                                format!("{} {}", line::local_date(t), line::local_time(t, false))
                            )
                        })
                        .unwrap_or_else(|| tx!("chat_timeout", "Timeout")),
                )
            };
            let mut meta = format!("{until} · {}", txf!("chat_by", "by %s", by));
            if let Some(r) = details.reason.filter(|r| !r.is_empty()) {
                meta.push_str(" · ");
                meta.push_str(&r);
            }
            let n = name.clone();
            // A flat row (hundreds of cards are heavy to draw).
            col = col.child(
                div()
                    .id(("ban-row", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(theme::S2))
                    .py(px(6.))
                    .rounded(px(theme::R_SM))
                    .hover(|s| s.bg(theme::hover()))
                    .child(ui::icon(icon, 14.).flex_none().text_color(theme::danger()))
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
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .truncate()
                                    .child(meta),
                            ),
                    )
                    .child(
                        super::glass_button(
                            ("unban-row", i),
                            "user-check",
                            tx!("chat_unban", "Unban"),
                            false,
                        )
                        .on_click(
                            cx.listener(move |panel, _: &ClickEvent, _, cx| panel.unban(&n, cx)),
                        ),
                    ),
            );
        }
        if total > limit {
            col = col.child(
                div().flex().justify_center().pt(px(theme::S2)).child(
                    widgets::button_icon(
                        "bans-more",
                        Some("chevron-down"),
                        txf!("chat_show_more_n", "Show more (%d)", (total - limit) as i64),
                    )
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                        panel.bans_limit += super::BANS_PAGE;
                        cx.notify();
                    })),
                ),
            );
        }
        col.into_any_element()
    }
}

/// The units of the custom length editor, with their size in the mode's own unit.
fn custom_units(mode: CustomMode) -> Vec<(SharedString, i64)> {
    match mode {
        CustomMode::Slow => vec![
            (tx!("mod_unit_seconds", "Seconds"), 1),
            (tx!("mod_unit_minutes", "Minutes"), 60),
        ],
        CustomMode::Follow => vec![
            (tx!("mod_unit_minutes", "Minutes"), 1),
            (tx!("mod_unit_hours", "Hours"), 60),
            (tx!("mod_unit_days", "Days"), 1440),
        ],
        CustomMode::AccountAge => vec![
            (tx!("mod_unit_hours", "Hours"), 3600),
            (tx!("mod_unit_days", "Days"), 86_400),
            (tx!("mod_unit_weeks", "Weeks"), 604_800),
            (tx!("mod_unit_months", "Months"), MONTH),
            (tx!("mod_unit_years", "Years"), YEAR),
        ],
    }
}

/// A setting with its control: laid out like the tools list's rows (`menu_item`) under it.
pub(super) fn mode_row(icon: &str, label: SharedString, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .min_h(px(38.))
        .py(px(4.))
        .text_sm()
        .child(ui::icon(icon, 16.).flex_none().text_color(theme::muted()))
        // A long label wraps (in a narrow pane) instead of being cut.
        .child(div().flex_1().min_w_0().whitespace_normal().child(label))
        .child(control)
}

fn t_cancel() -> SharedString {
    tx!("cancel", "Cancel")
}

/// The languages a stream can be set to, as Kick names them.
const LANGUAGES: &[&str] = &[
    "English",
    "Turkish",
    "Spanish",
    "Portuguese",
    "French",
    "German",
    "Italian",
    "Arabic",
    "Russian",
    "Polish",
    "Dutch",
    "Swedish",
    "Norwegian",
    "Danish",
    "Finnish",
    "Greek",
    "Czech",
    "Hungarian",
    "Romanian",
    "Ukrainian",
    "Bulgarian",
    "Serbian",
    "Croatian",
    "Hebrew",
    "Persian",
    "Hindi",
    "Urdu",
    "Bengali",
    "Indonesian",
    "Malay",
    "Filipino",
    "Thai",
    "Vietnamese",
    "Japanese",
    "Korean",
    "Chinese",
    "Other",
];

/// A named line of the stream info: icon and name, its value at the end.
fn info_row(icon: &str, label: SharedString, value: AnyElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .text_sm()
        .child(ui::icon(icon, 15.).text_color(theme::muted()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme::muted())
                .child(label),
        )
        .child(div().flex_none().child(value))
}
