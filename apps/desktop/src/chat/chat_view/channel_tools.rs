//! The rest of Kick's "Channel actions" widget: blocked words, AI moderation levels, the viewer count switch,
//! raids and goals. The chat modes are in the `modtools` module.

use super::sheets::{empty_state, failed, input, input_icon, loading_rows, picker, section};
use super::{ChatPanel, Load};
use crate::{system::rt, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, prelude::*, px,
};
use gpui_component::Disableable;
use gpui_component::switch::Switch;
use kciktv_core::api_chat::{ChannelGoal, GoalEmote, ModerationRules};
use std::time::Duration;

/// A channel to raid: its slug, name, picture and viewers (None: not live, or unknown).
#[derive(Clone, Debug)]
pub(super) struct RaidTarget {
    slug: String,
    name: String,
    picture: Option<String>,
    viewers: Option<i64>,
    live: bool,
}

/// What the channel tools have read and what is being edited. Reset with the channel (in `Extras`).
#[derive(Default)]
pub(super) struct ToolsState {
    pub(super) banned_words: Load<Vec<String>>,
    pub(super) rules: Load<ModerationRules>,
    /// The levels being edited (saved with Save).
    pub(super) rules_draft: Option<ModerationRules>,
    pub(super) show_view_count: Load<Option<bool>>,
    pub(super) goals: Load<Vec<ChannelGoal>>,
    pub(super) goal_emotes: Vec<GoalEmote>,
    /// The new goal: its kind, length in days (0: open-ended) and emote.
    pub(super) goal_kind: Option<&'static str>,
    pub(super) goal_days: i64,
    pub(super) goal_emote: Option<String>,
    /// Followed channels live now (the raid list before anything is searched).
    pub(super) raid_live: Load<Vec<RaidTarget>>,
    pub(super) raid_hits: Vec<RaidTarget>,
    pub(super) raid_search: u64,
    pub(super) raid_pick: Option<RaidTarget>,
}

/// Goal kinds as Kick names them.
const GOAL_KINDS: &[&str] = &["followers", "subscriptions", "kicks"];
/// A new goal's length in days (0: until it is reached or ended).
const GOAL_DAYS: &[i64] = &[0, 1, 3, 7, 14, 30];

fn goal_label(kind: &str) -> SharedString {
    match kind {
        "followers" => tx!("mod_goal_followers", "Followers goal"),
        "subscriptions" => tx!("mod_goal_subs", "Subscriptions goal"),
        _ => tx!("mod_goal_kicks", "KICKs goal"),
    }
}

fn goal_icon(kind: &str) -> &'static str {
    match kind {
        "followers" => "heart",
        "subscriptions" => "star",
        _ => "kicks",
    }
}

fn days_label(days: i64) -> SharedString {
    if days == 0 {
        tx!("mod_goal_no_end", "No end date")
    } else {
        super::span(days * 86_400)
    }
}

/// The AI moderation's kinds of message: (field, label, toggle only).
fn rule_kinds() -> [(&'static str, SharedString, bool); 8] {
    [
        (
            "sexual_content",
            tx!("mod_ai_sexual", "Sexual content"),
            false,
        ),
        ("hate_speech", tx!("mod_ai_hate", "Hate speech"), false),
        ("violence", tx!("mod_ai_violence", "Violence"), false),
        ("bullying", tx!("mod_ai_bullying", "Bullying"), false),
        ("drugs", tx!("mod_ai_drugs", "Drugs"), false),
        ("weapons", tx!("mod_ai_weapons", "Weapons"), false),
        ("gibberish", tx!("mod_ai_gibberish", "Gibberish"), true),
        ("spam", tx!("mod_ai_spam", "Spam"), true),
    ]
}

fn rule_get(r: &ModerationRules, field: &str) -> i64 {
    match field {
        "sexual_content" => r.sexual_content,
        "hate_speech" => r.hate_speech,
        "violence" => r.violence,
        "bullying" => r.bullying,
        "drugs" => r.drugs,
        "weapons" => r.weapons,
        "gibberish" => r.gibberish,
        _ => r.spam,
    }
}

fn rule_set(r: &mut ModerationRules, field: &str, v: i64) {
    let slot = match field {
        "sexual_content" => &mut r.sexual_content,
        "hate_speech" => &mut r.hate_speech,
        "violence" => &mut r.violence,
        "bullying" => &mut r.bullying,
        "drugs" => &mut r.drugs,
        "weapons" => &mut r.weapons,
        "gibberish" => &mut r.gibberish,
        _ => &mut r.spam,
    };
    *slot = v;
}

fn level_label(level: i64) -> SharedString {
    match level {
        0 => tx!("mod_ai_level_off", "Unfiltered"),
        1 => tx!("mod_ai_level_low", "Low"),
        2 => tx!("mod_ai_level_medium", "Medium"),
        _ => tx!("mod_ai_level_high", "Maximum"),
    }
}

fn profile_label(profile: Option<usize>) -> SharedString {
    match profile {
        Some(0) => tx!("mod_ai_profile_unfiltered", "Unfiltered"),
        Some(1) => tx!("mod_ai_profile_minimal", "Minimal"),
        Some(2) => tx!("mod_ai_profile_moderate", "Moderate"),
        Some(3) => tx!("mod_ai_profile_maximum", "Maximum"),
        _ => tx!("chat_custom", "Custom"),
    }
}

impl ChatPanel {
    fn is_broadcaster(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.is_broadcaster)
    }

    pub(super) fn load_banned_words(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel_id else { return };
        self.extras.tools.banned_words = Load::Loading;
        self.act(
            async move { rt::api().banned_words(id).await },
            |panel, result, _| panel.extras.tools.banned_words = super::sheets::load_state(result),
            cx,
        );
    }

    pub(super) fn load_moderation_rules(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel_id else { return };
        self.extras.tools.rules = Load::Loading;
        self.extras.tools.rules_draft = None;
        self.act(
            async move { rt::api().moderation_rules(id).await },
            |panel, result, _| panel.extras.tools.rules = super::sheets::load_state(result),
            cx,
        );
    }

    pub(super) fn load_goals(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.extras.tools.goals = Load::Loading;
        let s = slug.clone();
        let s2 = slug.clone();
        self.act(
            async move { rt::api().channel_goals(&s).await },
            move |panel, result, _| {
                if let Ok(goals) = &result {
                    crate::chat::goals::set(&s2, goals.clone());
                }
                panel.extras.tools.goals = super::sheets::load_state(result)
            },
            cx,
        );
        if self.extras.tools.goal_emotes.is_empty() {
            self.act(
                async move { rt::api().goal_emotes(&slug).await },
                |panel, result, _| {
                    if let Ok(emotes) = result {
                        if panel.extras.tools.goal_emote.is_none() {
                            panel.extras.tools.goal_emote = emotes.first().map(|e| e.id.clone());
                        }
                        panel.extras.tools.goal_emotes = emotes;
                    }
                },
                cx,
            );
        }
    }

    pub(super) fn load_raid_list(&mut self, cx: &mut Context<Self>) {
        self.extras.tools.raid_live = Load::Loading;
        let own = self.slug().unwrap_or_default();
        self.act(
            async move { rt::api().followed_live().await },
            move |panel, result, _| {
                panel.extras.tools.raid_live = super::sheets::load_state(result.map(|items| {
                    items
                        .into_iter()
                        .filter_map(|item| {
                            let ch = item.channel.as_ref()?;
                            (!ch.slug.eq_ignore_ascii_case(&own)).then(|| RaidTarget {
                                slug: ch.slug.clone(),
                                name: ch.display_name().unwrap_or(&ch.slug).to_string(),
                                picture: ch.picture().map(str::to_string),
                                viewers: Some(item.viewer_count),
                                live: true,
                            })
                        })
                        .collect()
                }))
            },
            cx,
        );
    }

    /// The viewer count switch's state, read once a channel (the broadcaster's own).
    pub(super) fn ensure_view_count(&mut self, cx: &mut Context<Self>) {
        if !self.is_broadcaster() || !matches!(self.extras.tools.show_view_count, Load::Idle) {
            return;
        }
        let Some(id) = self.channel_id else { return };
        self.extras.tools.show_view_count = Load::Loading;
        self.act(
            async move { rt::api().show_view_count(id).await },
            |panel, result, _| {
                panel.extras.tools.show_view_count = super::sheets::load_state(result)
            },
            cx,
        );
    }

    /// Searches channels to raid for what's typed (after a short pause).
    pub(super) fn search_raid(&mut self, cx: &mut Context<Self>) {
        let query = self.forms.raid_search.read(cx).value().trim().to_string();
        self.extras.tools.raid_search += 1;
        let ticket = self.extras.tools.raid_search;
        if query.len() < 2 {
            self.extras.tools.raid_hits.clear();
            cx.notify();
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let current = this
                .update(cx, |p, _| p.extras.tools.raid_search == ticket)
                .unwrap_or(false);
            if !current {
                return;
            }
            let found = rt::spawn(async move { rt::api().search_items(&query).await }).await;
            let _ = this.update(cx, |panel, cx| {
                if panel.extras.tools.raid_search != ticket {
                    return;
                }
                let own = panel.slug().unwrap_or_default();
                if let Some(Ok(items)) = found {
                    panel.extras.tools.raid_hits = items
                        .into_iter()
                        .filter_map(|item| match item {
                            kciktv_core::models::search::SearchResultItem::Channel {
                                slug,
                                username,
                                is_live,
                                profile_pic,
                                ..
                            } if !slug.eq_ignore_ascii_case(&own) => Some(RaidTarget {
                                slug,
                                name: username,
                                picture: profile_pic,
                                viewers: None,
                                live: is_live,
                            }),
                            _ => None,
                        })
                        .take(12)
                        .collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn add_banned_word(&mut self, cx: &mut Context<Self>) {
        let word = self.forms.banned_word.read(cx).value().trim().to_string();
        let Some(id) = self.channel_id else { return };
        if word.is_empty() {
            return;
        }
        if let Load::Ready(words) = &self.extras.tools.banned_words
            && words.iter().any(|w| w.eq_ignore_ascii_case(&word))
        {
            self.flash(
                tx!(
                    "mod_banned_word_exists",
                    "This word is already in the list."
                ),
                true,
            );
            cx.notify();
            return;
        }
        if let Load::Ready(words) = &mut self.extras.tools.banned_words {
            words.push(word.clone());
        }
        let field = self.forms.banned_word.clone();
        self.set_input(&field, String::new());
        self.act(
            async move {
                rt::api()
                    .update_banned_words(id, vec![word], Vec::new())
                    .await
            },
            |panel, result, cx| {
                if let Err(e) = result {
                    panel.flash(e, true);
                    panel.load_banned_words(cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    fn remove_banned_words(&mut self, words: Vec<String>, cx: &mut Context<Self>) {
        let Some(id) = self.channel_id else { return };
        if let Load::Ready(list) = &mut self.extras.tools.banned_words {
            list.retain(|w| !words.contains(w));
        }
        self.act(
            async move { rt::api().update_banned_words(id, Vec::new(), words).await },
            |panel, result, cx| {
                if let Err(e) = result {
                    panel.flash(e, true);
                    panel.load_banned_words(cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    fn save_moderation_rules(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(rules)) = (self.channel_id, self.extras.tools.rules_draft) else {
            return;
        };
        self.act(
            async move { rt::api().update_moderation_rules(id, rules).await },
            move |panel, result, _| match result {
                Ok(()) => {
                    panel.extras.tools.rules = Load::Ready(rules);
                    panel.extras.tools.rules_draft = None;
                    panel.flash(tx!("chat_settings_updated", "Chat settings updated"), false);
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn set_view_count(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(id) = self.channel_id else { return };
        let before = match &self.extras.tools.show_view_count {
            Load::Ready(v) => *v,
            _ => None,
        };
        self.extras.tools.show_view_count = Load::Ready(Some(on));
        self.act(
            async move { rt::api().set_show_view_count(id, on).await },
            move |panel, result, _| match result {
                Ok(()) => panel.flash(
                    if on {
                        tx!("mod_view_count_visible", "Your viewer count is now visible")
                    } else {
                        tx!("mod_view_count_hidden", "Your viewer count is now hidden")
                    },
                    false,
                ),
                Err(e) => {
                    panel.extras.tools.show_view_count = Load::Ready(before);
                    panel.flash(e, true);
                }
            },
            cx,
        );
        cx.notify();
    }

    fn start_raid(&mut self, target: RaidTarget, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let name = target.name.clone();
        self.act(
            async move { rt::api().raid(&slug, &name).await },
            move |panel, result, _| match result {
                Ok(()) => {
                    panel.extras.tools.raid_pick = None;
                    panel.sheet = None;
                    panel.flash(
                        txf!("mod_raid_started", "Raiding %s", target.name.clone()),
                        false,
                    );
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    fn create_goal(&mut self, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        let Some(kind) = self.extras.tools.goal_kind else {
            return;
        };
        let Ok(target) = self
            .forms
            .goal_target
            .read(cx)
            .value()
            .trim()
            .parse::<i64>()
        else {
            self.flash(
                tx!("mod_error_invalid_input", "Please enter a valid number."),
                true,
            );
            cx.notify();
            return;
        };
        if target <= 0 {
            self.flash(
                tx!("mod_error_invalid_input", "Please enter a valid number."),
                true,
            );
            cx.notify();
            return;
        }
        // As Kick: the last second of the chosen day, in UTC.
        let days = self.extras.tools.goal_days;
        let end = (days > 0).then(|| {
            let end = chrono::Utc::now() + chrono::Duration::days(days);
            end.date_naive()
                .and_hms_opt(23, 59, 59)
                .map(|t| {
                    t.and_utc()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                })
                .unwrap_or_default()
        });
        let emote = self.extras.tools.goal_emote.clone();
        self.act(
            async move { rt::api().create_goal(&slug, kind, target, end, emote).await },
            |panel, result, cx| match result {
                Ok(()) => {
                    panel.flash(tx!("mod_goal_created", "Goal set"), false);
                    let field = panel.forms.goal_target.clone();
                    panel.set_input(&field, String::new());
                    panel.load_goals(cx);
                }
                Err(e) => panel.flash(goal_error(e), true),
            },
            cx,
        );
    }

    fn end_goal(&mut self, goal_id: String, cx: &mut Context<Self>) {
        let Some(slug) = self.slug() else { return };
        self.act(
            async move { rt::api().end_goal(&slug, &goal_id).await },
            |panel, result, cx| match result {
                Ok(()) => {
                    panel.flash(tx!("mod_goal_ended", "Goal ended"), false);
                    panel.load_goals(cx);
                }
                Err(e) => panel.flash(e, true),
            },
            cx,
        );
    }

    /// Blocked words and AI moderation: rows under the chat options.
    pub(super) fn chat_option_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![
            super::sheets::menu_item(
                "mod-banned-words",
                "message-square-off",
                tx!("mod_banned_words", "Blocked words"),
                0,
            )
            .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                panel.open_sheet(super::Sheet::BannedWords, cx)
            }))
            .into_any_element(),
        ];
        if self.is_broadcaster() {
            rows.push(
                super::sheets::menu_item(
                    "mod-ai-moderation",
                    "bot",
                    tx!("mod_ai_moderation", "AI chat moderation"),
                    0,
                )
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.open_sheet(super::Sheet::AiModeration, cx)
                }))
                .into_any_element(),
            );
        }
        rows
    }

    /// The viewer count switch, raid and goals: rows of the channel options (the broadcaster's).
    pub(super) fn channel_option_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.is_broadcaster() {
            return Vec::new();
        }
        self.ensure_view_count(cx);
        let shown = matches!(self.extras.tools.show_view_count, Load::Ready(Some(true)));
        let ready = matches!(self.extras.tools.show_view_count, Load::Ready(Some(_)));
        let goals = match &self.extras.tools.goals {
            Load::Ready(g) => g.iter().filter(|g| g.achieved_at.is_none()).count(),
            _ => 0,
        };
        vec![
            super::modtools::mode_row(
                "eye",
                tx!("mod_show_view_count", "Show viewer count"),
                Switch::new("mode-view-count")
                    .checked(shown)
                    .disabled(!ready)
                    .on_click(cx.listener(|panel, on: &bool, _, cx| panel.set_view_count(*on, cx))),
            )
            .into_any_element(),
            super::sheets::menu_item("mod-raid", "rocket", tx!("mod_raid", "Raid a channel"), 0)
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.open_sheet(super::Sheet::Raid, cx)
                }))
                .into_any_element(),
            super::sheets::menu_item("mod-goals", "target", tx!("mod_goals", "Set goals"), goals)
                .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                    panel.open_sheet(super::Sheet::Goals, cx)
                }))
                .into_any_element(),
        ]
    }

    pub(super) fn banned_words_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let add = div()
            .flex()
            .items_center()
            .gap(px(theme::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(input(&self.forms.banned_word, 34.)),
            )
            .child(
                widgets::primary_button("banned-word-add", tx!("mod_add", "Add"))
                    .h(px(34.))
                    .px(px(14.))
                    .on_click(
                        cx.listener(|panel, _: &ClickEvent, _, cx| panel.add_banned_word(cx)),
                    ),
            );
        let head = div()
            .flex()
            .flex_col()
            .gap(px(theme::S2))
            .child(div().text_sm().text_color(theme::muted()).child(tx!(
                "mod_banned_words_hint",
                "Words added here are blocked in your chat automatically."
            )))
            .child(add);
        let words = match &self.extras.tools.banned_words {
            Load::Ready(words) => words.clone(),
            Load::Failed(e) => {
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .child(head)
                    .child(failed(e.clone()))
                    .into_any_element();
            }
            _ => {
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .child(head)
                    .child(loading_rows("banned-words-load", 3))
                    .into_any_element();
            }
        };
        let mut col = div().flex().flex_col().gap(px(theme::S3)).child(head);
        if words.is_empty() {
            return col
                .child(empty_state(
                    "message-square-off",
                    tx!("mod_no_banned_words", "No blocked words yet."),
                ))
                .into_any_element();
        }
        let mut list = div().flex().flex_wrap().gap(px(6.));
        for (i, word) in words.iter().enumerate() {
            let w = word.clone();
            list = list.child(
                div()
                    .id(("banned-word", i))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(28.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded(px(theme::R_SM))
                    .bg(theme::ink(0.06))
                    .border_1()
                    .border_color(theme::edge())
                    .text_sm()
                    .child(word.clone())
                    .child(
                        div()
                            .id(("banned-word-x", i))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .child(ui::icon("x", 12.).text_color(theme::muted()))
                            .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                                panel.remove_banned_words(vec![w.clone()], cx)
                            })),
                    ),
            );
        }
        let all = words.clone();
        col = col.child(list).child(
            div().flex().child(
                widgets::button(
                    "banned-words-clear",
                    tx!("mod_banned_words_clear", "Remove all"),
                )
                .h(px(30.))
                .px(px(10.))
                .text_xs()
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    let all = all.clone();
                    panel.ask_confirm(
                        "banned-words-clear",
                        tx!(
                            "mod_banned_words_clear_confirm",
                            "Remove every blocked word?"
                        ),
                        tx!("mod_banned_words_clear", "Remove all"),
                        true,
                        move |p, cx| p.remove_banned_words(all.clone(), cx),
                        cx,
                    )
                })),
            ),
        );
        col.children(self.confirm_row("banned-words-clear", cx))
            .into_any_element()
    }

    pub(super) fn ai_moderation_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let saved = match &self.extras.tools.rules {
            Load::Ready(r) => *r,
            Load::Failed(e) => return failed(e.clone()),
            _ => return loading_rows("ai-rules-load", 6),
        };
        let rules = self.extras.tools.rules_draft.unwrap_or(saved);
        let dirty = rules != saved;
        let panel = cx.weak_entity();
        let profile = rules.profile();
        let profiles = {
            let panel = panel.clone();
            picker(
                "ai-profile",
                None,
                profile_label(profile),
                move |mut menu, _, _| {
                    for (i, p) in ModerationRules::PROFILES.iter().copied().enumerate() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(profile_label(Some(i)))
                                .checked(profile == Some(i))
                                .on_click(move |_, _, cx| {
                                    let _ = panel.update(cx, |panel, cx| {
                                        panel.extras.tools.rules_draft = Some(p);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            )
        };
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .child(
                div().text_sm().text_color(theme::muted()).child(tx!(
                    "mod_ai_hint",
                    "AI moderation uses machine learning to hold back possibly harmful or unwanted messages, \
                     at the levels you choose."
                )),
            )
            .child(super::modtools::mode_row(
                "gauge",
                tx!("mod_ai_profile", "Overall level"),
                profiles,
            ));
        let mut kinds = section(tx!("mod_ai_categories", "Categories"));
        for (field, label, toggle) in rule_kinds() {
            let value = rule_get(&rules, field);
            let control = if toggle {
                Switch::new(SharedString::from(format!("ai-{field}")))
                    .checked(value > 0)
                    .on_click(cx.listener(move |panel, on: &bool, _, cx| {
                        let mut draft = panel.extras.tools.rules_draft.unwrap_or(saved);
                        rule_set(&mut draft, field, i64::from(*on));
                        panel.extras.tools.rules_draft = Some(draft);
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                // Hate speech is never let through entirely.
                let min = if field == "hate_speech" { 1 } else { 0 };
                let panel = panel.clone();
                picker(
                    SharedString::from(format!("ai-{field}")),
                    None,
                    level_label(value),
                    move |mut menu, _, _| {
                        for level in min..=3 {
                            let panel = panel.clone();
                            menu = menu.item(
                                gpui_component::menu::PopupMenuItem::new(level_label(level))
                                    .checked(value == level)
                                    .on_click(move |_, _, cx| {
                                        let _ = panel.update(cx, |panel, cx| {
                                            let mut draft =
                                                panel.extras.tools.rules_draft.unwrap_or(saved);
                                            rule_set(&mut draft, field, level);
                                            panel.extras.tools.rules_draft = Some(draft);
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    },
                )
                .into_any_element()
            };
            kinds = kinds.child(super::modtools::mode_row("shield-alert", label, control));
        }
        col = col.child(kinds);
        col.child(
            div()
                .flex()
                .gap(px(theme::S3))
                .pt(px(theme::S1))
                .child(
                    widgets::button("ai-cancel", tx!("cancel", "Cancel"))
                        .flex_1()
                        .justify_center()
                        .h(px(36.))
                        .when(!dirty, |b| b.opacity(0.5))
                        .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| {
                            panel.extras.tools.rules_draft = None;
                            cx.notify();
                        })),
                )
                .child(
                    widgets::primary_button("ai-save", tx!("mod_save_changes", "Save changes"))
                        .flex_1()
                        .justify_center()
                        .h(px(36.))
                        .when(!dirty, |b| b.opacity(0.5))
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            if dirty {
                                panel.save_moderation_rules(cx)
                            }
                        })),
                ),
        )
        .into_any_element()
    }

    pub(super) fn raid_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let searching = !self.forms.raid_search.read(cx).value().trim().is_empty();
        let mut col = div().flex().flex_col().gap(px(theme::S3)).child(input_icon(
            &self.forms.raid_search,
            "search",
            34.,
        ));
        let list = if searching {
            self.extras.tools.raid_hits.clone()
        } else {
            match &self.extras.tools.raid_live {
                Load::Ready(l) => l.clone(),
                Load::Failed(e) => return col.child(failed(e.clone())).into_any_element(),
                _ => return col.child(loading_rows("raid-load", 4)).into_any_element(),
            }
        };
        if !searching {
            col = col.child(widgets::caps_label(tx!(
                "mod_raid_live_follows",
                "Live channels you follow"
            )));
        }
        if list.is_empty() {
            return col
                .child(empty_state(
                    "search-x",
                    if searching {
                        tx!("no_results_found", "No results found")
                    } else {
                        tx!(
                            "mod_raid_none_live",
                            "None of the channels you follow is live."
                        )
                    },
                ))
                .into_any_element();
        }
        let pick = self.extras.tools.raid_pick.as_ref().map(|p| p.slug.clone());
        let mut rows = div().flex().flex_col().gap(px(2.));
        for (i, target) in list.into_iter().enumerate() {
            let on = pick.as_deref() == Some(target.slug.as_str());
            let picture = target
                .picture
                .as_deref()
                .and_then(|u| crate::ui::images::get(u, cx));
            let meta: SharedString = match (target.live, target.viewers) {
                (true, Some(v)) => txf!("mod_raid_watching", "%s watching", v.to_string()),
                (true, None) => tx!("live", "Live"),
                _ => tx!("offline", "Offline"),
            };
            let t = target.clone();
            rows = rows.child(
                div()
                    .id(("raid-target", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(48.))
                    .px(px(8.))
                    .rounded(px(theme::R_MD))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::hover()))
                    .when(!target.live, |d| d.opacity(0.5))
                    .hover(|s| s.bg(theme::hover()))
                    .child(
                        div()
                            .flex_none()
                            .size(px(32.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(theme::ink(0.08))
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
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(target.name.clone()),
                            )
                            .child(div().text_xs().text_color(theme::muted()).child(meta)),
                    )
                    .when(on, |d| {
                        d.child(ui::icon("check", 16.).text_color(theme::accent()))
                    })
                    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                        if t.live {
                            panel.extras.tools.raid_pick = Some(t.clone());
                            cx.notify();
                        }
                    })),
            );
        }
        col = col.child(rows);
        if let Some(target) = self.extras.tools.raid_pick.clone() {
            let key = format!("raid:{}", target.slug);
            let k = key.clone();
            col = col
                .child(
                    widgets::primary_button(
                        "raid-start",
                        txf!("mod_raid_start", "Raid %s", target.name.clone()),
                    )
                    .justify_center()
                    .h(px(38.))
                    .on_click(cx.listener(
                        move |panel, _: &ClickEvent, _, cx| {
                            let t = target.clone();
                            panel.ask_confirm(
                                k.clone(),
                                txf!(
                                    "mod_raid_confirm",
                                    "Send your viewers to %s?",
                                    target.name.clone()
                                ),
                                tx!("mod_raid_start_short", "Start raid"),
                                false,
                                move |p, cx| p.start_raid(t.clone(), cx),
                                cx,
                            )
                        },
                    )),
                )
                .children(self.confirm_row(&key, cx));
        }
        col.into_any_element()
    }

    pub(super) fn goals_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let goals = match &self.extras.tools.goals {
            Load::Ready(g) => g.clone(),
            Load::Failed(e) => return failed(e.clone()),
            _ => return loading_rows("goals-load", 3),
        };
        let active: Vec<ChannelGoal> = goals
            .into_iter()
            .filter(|g| g.achieved_at.is_none())
            .collect();
        let mut col = div().flex().flex_col().gap(px(theme::S4));
        if !active.is_empty() {
            let mut list = section(tx!("mod_goals_active", "Active goals"));
            for (i, goal) in active.iter().enumerate() {
                let frac = if goal.target_value > 0 {
                    (goal.current_value as f32 / goal.target_value as f32).clamp(0., 1.)
                } else {
                    0.
                };
                let id = goal.id.clone();
                let key = format!("goal-end:{}", goal.id);
                let k = key.clone();
                let kind = goal.kind.clone();
                list = list
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .p(px(theme::S3))
                            .rounded(px(theme::R_MD))
                            .bg(theme::ink(0.05))
                            .border_1()
                            .border_color(theme::edge())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        ui::icon(goal_icon(&goal.kind), 15.)
                                            .text_color(theme::accent()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(goal_label(&goal.kind)),
                                    )
                                    .child(div().text_sm().text_color(theme::muted()).child(
                                        SharedString::from(format!(
                                            "{} / {}",
                                            goal.current_value, goal.target_value
                                        )),
                                    )),
                            )
                            .child(
                                div()
                                    .h(px(6.))
                                    .w_full()
                                    .rounded_full()
                                    .bg(theme::ink(0.08))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(frac))
                                            .rounded_full()
                                            .bg(theme::accent()),
                                    ),
                            )
                            .child(
                                div().flex().child(
                                    widgets::danger_button(
                                        ("goal-end", i),
                                        None,
                                        tx!("mod_goal_end", "End goal"),
                                    )
                                    .h(px(28.))
                                    .px(px(10.))
                                    .text_xs()
                                    .on_click(cx.listener(
                                        move |panel, _: &ClickEvent, _, cx| {
                                            let id = id.clone();
                                            panel.ask_confirm(
                                            k.clone(),
                                            tx!(
                                                "mod_goal_end_confirm",
                                                "Ending it now resets its progress. End this goal?"
                                            ),
                                            goal_label(&kind),
                                            true,
                                            move |p, cx| p.end_goal(id.clone(), cx),
                                            cx,
                                        )
                                        },
                                    )),
                                ),
                            ),
                    )
                    .children(self.confirm_row(&key, cx));
            }
            col = col.child(list);
        }
        // A new goal, of a kind not running yet.
        let free: Vec<&'static str> = GOAL_KINDS
            .iter()
            .copied()
            .filter(|k| !active.iter().any(|g| g.kind == *k))
            .collect();
        if free.is_empty() {
            return col.into_any_element();
        }
        let kind = self
            .extras
            .tools
            .goal_kind
            .filter(|k| free.contains(k))
            .unwrap_or(free[0]);
        self.extras.tools.goal_kind = Some(kind);
        let panel = cx.weak_entity();
        let kinds = {
            let panel = panel.clone();
            let free = free.clone();
            picker(
                "goal-kind",
                Some(goal_icon(kind)),
                goal_label(kind),
                move |mut menu, _, _| {
                    for k in free.iter().copied() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(goal_label(k))
                                .checked(k == kind)
                                .on_click(move |_, _, cx| {
                                    let _ = panel.update(cx, |p, cx| {
                                        p.extras.tools.goal_kind = Some(k);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            )
        };
        let days = self.extras.tools.goal_days;
        let ends = {
            let panel = panel.clone();
            picker(
                "goal-days",
                Some("calendar"),
                days_label(days),
                move |mut menu, _, _| {
                    for d in GOAL_DAYS.iter().copied() {
                        let panel = panel.clone();
                        menu = menu.item(
                            gpui_component::menu::PopupMenuItem::new(days_label(d))
                                .checked(d == days)
                                .on_click(move |_, _, cx| {
                                    let _ = panel.update(cx, |p, cx| {
                                        p.extras.tools.goal_days = d;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            )
        };
        let emote = self.extras.tools.goal_emote.clone();
        let chosen = emote
            .as_ref()
            .and_then(|id| self.extras.tools.goal_emotes.iter().find(|e| &e.id == id))
            .cloned();
        let emotes = {
            use gpui_component::Sizable;
            use gpui_component::button::Button;
            use gpui_component::menu::DropdownMenu;
            let panel = panel.clone();
            let list = self.extras.tools.goal_emotes.clone();
            let mut button = Button::new("goal-emote")
                .outline()
                .small()
                .dropdown_caret(true);
            button = match &chosen {
                Some(e) => button.child(emote_label(e, 18., cx)),
                None => button.label("–"),
            };
            button.dropdown_menu_with_anchor(gpui::Corner::TopRight, move |mut menu, _, _| {
                menu = menu.min_w(px(200.)).max_h(px(360.)).scrollable(true);
                for e in list.iter() {
                    let panel = panel.clone();
                    let id = e.id.clone();
                    let shown = e.clone();
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::element(move |_, cx| {
                            emote_label(&shown, 22., cx)
                        })
                        .checked(emote.as_deref() == Some(e.id.as_str()))
                        .on_click(move |_, _, cx| {
                            let id = id.clone();
                            let _ = panel.update(cx, |p, cx| {
                                p.extras.tools.goal_emote = Some(id);
                                cx.notify();
                            });
                        }),
                    );
                }
                menu
            })
        };
        let form = section(tx!("mod_goal_new", "New goal"))
            .child(super::modtools::mode_row(
                goal_icon(kind),
                tx!("mod_goal_kind", "Goal"),
                kinds,
            ))
            .child(super::modtools::mode_row(
                "target",
                tx!("mod_goal_target", "Target"),
                div().w(px(120.)).child(input(&self.forms.goal_target, 30.)),
            ))
            .child(super::modtools::mode_row(
                "calendar",
                tx!("mod_goal_end_date", "End date"),
                ends,
            ))
            .when(!self.extras.tools.goal_emotes.is_empty(), |d| {
                d.child(super::modtools::mode_row(
                    "smile",
                    tx!("mod_goal_emote", "Progress bar emote"),
                    emotes,
                ))
            })
            .child(
                widgets::primary_button("goal-create", tx!("mod_goal_create", "Set goal"))
                    .justify_center()
                    .h(px(38.))
                    .on_click(cx.listener(|panel, _: &ClickEvent, _, cx| panel.create_goal(cx))),
            );
        col.child(form).into_any_element()
    }
}

/// An emote of the goal picker: its picture and name.
fn emote_label(e: &GoalEmote, size: f32, cx: &mut gpui::App) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        // Through the app's picture cache (GPUI fetches no URLs itself here); a blank square until it's in.
        .child(
            match crate::ui::images::still(&crate::chat::goals::emote_url(&e.id), size, cx) {
                Some(picture) => gpui::img(picture)
                    .flex_none()
                    .size(px(size))
                    .object_fit(gpui::ObjectFit::Contain)
                    .into_any_element(),
                None => div().flex_none().size(px(size)).into_any_element(),
            },
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(e.name.clone())),
        )
}

/// Kick's error for a new goal, in words when it's a known one.
fn goal_error(e: String) -> SharedString {
    if e.contains("current_value") {
        tx!(
            "mod_error_goal_target_low",
            "The target must be higher than the current count."
        )
    } else {
        e.into()
    }
}
