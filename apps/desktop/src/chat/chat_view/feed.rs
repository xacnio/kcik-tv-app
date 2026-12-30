//! The mod log and the activity feed: chips that switch event categories on and off, and a row per event
//! worded in the UI language from the event's type and data (not the core's English line).

use super::sheets::{empty_state, failed, loading_rows};
use super::{ChatPanel, Load, Sheet, span};
use crate::system::i18n::{t, tf};
use crate::{ui::theme, ui, ui::widgets};
use gpui::{
    Context, FontWeight, HighlightStyle, Hsla, IntoElement, ParentElement, SharedString, Styled,
    StyledText, div, prelude::*, px,
};
use kciktv_core::api_chat::FeedEntry;
use serde_json::Value;

/// A category: its key, the chip's label key and the event types in it.
type Category = (&'static str, &'static str, &'static [&'static str]);

const MOD_MODES: &[&str] = &[
    "SlowModeEnabled",
    "SlowModeDisabled",
    "SlowModeUpdated",
    "FollowersOnlyEnabled",
    "FollowersOnlyDisabled",
    "SubscribersOnlyEnabled",
    "SubscribersOnlyDisabled",
    "EmotesOnlyEnabled",
    "EmotesOnlyDisabled",
    "ChatModeChanged",
    "ChatModeUpdated",
];

/// A banned user asked to be let back in (its row opens the unban requests on it).
pub(super) const UNBAN_REQUEST: &str = "UnbanRequestSubmitted";

const MODLOG: &[Category] = &[
    (
        "bans",
        "mod_log_filter_bans_unbans",
        &["BannedUserAdded", "BannedUserDeleted"],
    ),
    (
        "timeouts",
        "mod_log_filter_timeouts",
        &["UserTimeouted", "UserTimeoutRemoved"],
    ),
    ("deleted", "mod_log_filter_deleted", &["MessageDeleted"]),
    ("unban", "unban_requests", &[UNBAN_REQUEST]),
    (
        "pins",
        "mod_log_filter_pin_unpin",
        &["MessagePinned", "MessageUnpinned"],
    ),
    ("modes", "mod_log_filter_chat_mode", MOD_MODES),
    (
        "words",
        "mod_log_filter_banned_words",
        &["BannedWordAdded", "BannedWordRemoved"],
    ),
    (
        "polls",
        "mod_log_filter_polls",
        &[
            "PollCreated",
            "PollUpdated",
            "PollCompleted",
            "PollCancelled",
            "PollDeleted",
        ],
    ),
    (
        "title",
        "mod_log_filter_title",
        &["TitleUpdated", "TitleChanged", "StreamTitleUpdated"],
    ),
    (
        "category",
        "mod_log_filter_category",
        &["CategoryChanged", "CategoryUpdated"],
    ),
    (
        "language",
        "mod_log_filter_language",
        &["LanguageChanged", "LanguageUpdated"],
    ),
    (
        "mature",
        "mod_log_filter_mature",
        &[
            "MatureContentEnabled",
            "MatureContentDisabled",
            "MatureContentUpdated",
            "MatureModeUpdated",
        ],
    ),
];

const ACTIVITY: &[Category] = &[
    ("follows", "activity_filter_followers", &["FollowerAdded"]),
    (
        "unfollows",
        "activity_filter_unfollowers",
        &["FollowerDeleted"],
    ),
    (
        "subs",
        "activity_filter_subscribers",
        &[
            "SubscriptionNew",
            "SubscriptionCreated",
            "SubscriptionRenewed",
            "CelebrationConsumed",
        ],
    ),
    (
        "gifts",
        "activity_filter_gifted_subs",
        &["GiftedSubscriptions", "SubscriptionGifted"],
    ),
    (
        "hosts",
        "activity_filter_hosts",
        &[
            "HostStart",
            "HostEnd",
            "HostBegin",
            "HostStop",
            "HostReceived",
        ],
    ),
    ("rewards", "activity_filter_rewards", &["RedeemedReward"]),
    ("kicks", "activity_filter_kicks", &["KicksGifted"]),
    (
        "first_chat",
        "activity_filter_first_chat",
        &["FirstTimeChatter"],
    ),
    (
        "follower_goals",
        "activity_filter_follower_goals",
        &[
            "FollowerGoal",
            "FollowerGoalProgress",
            "FollowerGoalStart",
            "FollowerGoalEnd",
            "FollowersGoalCreated",
            "FollowersGoalCanceled",
            "FollowersGoalAchieved",
        ],
    ),
    (
        "sub_goals",
        "activity_filter_subscriber_goals",
        &[
            "SubscriberGoal",
            "SubscriberGoalProgress",
            "SubscriberGoalStart",
            "SubscriberGoalEnd",
            "SubscriptionsGoalCreated",
            "SubscriptionsGoalCanceled",
            "SubscriptionsGoalAchieved",
        ],
    ),
    (
        "kicks_goals",
        "activity_filter_kicks_goals",
        &["KicksGoalCreated", "KicksGoalCanceled", "KicksGoalAchieved"],
    ),
    (
        "engagement",
        "activity_filter_channel_engagement",
        &["ChannelEngagement", "ChannelEngagementUpdate"],
    ),
];

fn category_of(table: &'static [Category], kind: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(_, _, kinds)| kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)))
        .map(|(key, _, _)| *key)
}

fn text_at<'a>(data: &'a Value, paths: &[&str]) -> Option<&'a str> {
    paths
        .iter()
        .find_map(|p| data.pointer(p).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// "FollowerGoalProgress" → "Follower goal progress".
fn pretty_kind(kind: &str) -> String {
    let mut out = String::new();
    for (i, c) in kind.replace('_', " ").chars().enumerate() {
        if c.is_uppercase() && i > 0 && !out.ends_with(' ') {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max).collect::<String>())
    } else {
        text.to_string()
    }
}

/// A line of an event with parts set off: (part, colour; none = bold in the line's colour).
struct Marked {
    text: String,
    marks: Vec<(String, Option<Hsla>)>,
}

impl Marked {
    fn plain(text: impl std::fmt::Display) -> Self {
        Marked {
            text: text.to_string(),
            marks: Vec::new(),
        }
    }

    fn mark(mut self, part: &str, color: Option<Hsla>) -> Self {
        if !part.is_empty() {
            self.marks.push((part.to_string(), color));
        }
        self
    }

    /// The line with the parts that are `users`' names clickable: each opens the user's card in `panel`.
    fn render_linked(
        self,
        base: Hsla,
        id: (&'static str, usize),
        users: &[String],
        panel: gpui::WeakEntity<ChatPanel>,
    ) -> gpui::AnyElement {
        let names: Vec<(std::ops::Range<usize>, String)> = self
            .marks
            .iter()
            .filter(|(part, _)| users.iter().any(|u| u == part))
            .filter_map(|(part, _)| {
                let start = self.text.rfind(part.as_str())?;
                Some((start..start + part.len(), part.clone()))
            })
            .collect();
        let styled = self.render(base);
        if names.is_empty() {
            return styled.into_any_element();
        }
        let ranges = names.iter().map(|(r, _)| r.clone()).collect();
        gpui::InteractiveText::new(id, styled)
            .on_click(ranges, move |ix, _, cx| {
                if let Some((_, name)) = names.get(ix) {
                    let name = name.clone();
                    let _ = panel.update(cx, |panel, cx| {
                        panel.open_user(&name, &name.to_lowercase(), None, None, cx)
                    });
                }
            })
            .into_any_element()
    }

    fn render(self, base: Hsla) -> StyledText {
        let mut ranges: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        for (part, color) in &self.marks {
            // The last match: names come after the words around them in most languages' strings.
            let Some(start) = self.text.rfind(part.as_str()) else {
                continue;
            };
            let range = start..start + part.len();
            if ranges
                .iter()
                .any(|(r, _)| r.start < range.end && range.start < r.end)
            {
                continue;
            }
            ranges.push((
                range,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    color: Some(color.unwrap_or(base)),
                    ..Default::default()
                },
            ));
        }
        ranges.sort_by_key(|(r, _)| r.start);
        StyledText::new(self.text).with_highlights(ranges)
    }
}

/// How an event shows: icon, tint, title, the line under it.
struct Row {
    icon: &'static str,
    tint: Hsla,
    title: Marked,
    sub: Option<Marked>,
}

/// Every user named in an event (its `username`s, the gift's recipients): their names open their cards.
fn usernames(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (key, value) in map {
                match (key.as_str(), value) {
                    ("username", Value::String(name)) if !name.is_empty() => out.push(name.clone()),
                    ("gifted_usernames", Value::Array(names)) => out.extend(
                        names
                            .iter()
                            .filter_map(|n| n.as_str())
                            .filter(|n| !n.is_empty())
                            .map(str::to_string),
                    ),
                    _ => usernames(value, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| usernames(item, out)),
        _ => {}
    }
}

fn hsla(c: gpui::Rgba) -> Hsla {
    c.into()
}

fn mod_row(e: &FeedEntry) -> Row {
    let d = &e.data;
    let unknown = t("unknown").to_string();
    let actor = text_at(d, &["/user/username"])
        .map(str::to_string)
        .unwrap_or(unknown);
    let target = text_at(d, &["/banned/username", "/target/username"]).map(str::to_string);
    let red = hsla(theme::danger());
    let green = hsla(theme::accent());
    let gray = hsla(theme::dim());
    let white = hsla(theme::text());
    let orange: Hsla = gpui::rgb(0xff8800).into();
    let acted = |key: &str| Marked::plain(format!("{actor} {}", t(key))).mark(&actor, None);
    let kind = e.kind.as_str();
    let is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(kind));
    if is(&["BannedUserAdded"]) {
        let by = t("mod_log_banned_by");
        Row {
            icon: "ban",
            tint: red,
            title: Marked::plain(target.clone().unwrap_or_else(|| actor.clone()))
                .mark(target.as_deref().unwrap_or(&actor), None),
            sub: Some({
                let mut m = Marked::plain(format!("{by} {actor}")).mark(&actor, Some(red));
                if let Some(r) = text_at(d, &["/ban/reason"])
                    .filter(|r| !r.eq_ignore_ascii_case("No reason provided"))
                {
                    m.text.push_str(" · ");
                    m.text.push_str(&tf("ban_reason_format", &[&r]));
                }
                m
            }),
        }
    } else if is(&["BannedUserDeleted"]) {
        let by = t("mod_log_unbanned_by");
        Row {
            icon: "user-check",
            tint: green,
            title: Marked::plain(target.clone().unwrap_or_else(|| actor.clone()))
                .mark(target.as_deref().unwrap_or(&actor), None),
            sub: Some(Marked::plain(format!("{by} {actor}")).mark(&actor, Some(green))),
        }
    } else if is(&["UserTimeouted"]) {
        let minutes = d
            .pointer("/ban/duration")
            .and_then(Value::as_i64)
            .filter(|m| *m > 0);
        let sub = match minutes {
            Some(m) => {
                let length = span(m * 60);
                Marked::plain(tf("chat_modlog_timed_out_for_by", &[&length, &actor]))
                    .mark(&length, Some(orange))
                    .mark(&actor, Some(orange))
            }
            None => {
                Marked::plain(tf("chat_modlog_timed_out_by", &[&actor])).mark(&actor, Some(orange))
            }
        };
        Row {
            icon: "hourglass",
            tint: orange,
            title: Marked::plain(target.clone().unwrap_or_else(|| actor.clone()))
                .mark(target.as_deref().unwrap_or(&actor), None),
            sub: Some(sub),
        }
    } else if is(&[UNBAN_REQUEST]) {
        let who = text_at(d, &["/user/username"]).unwrap_or("?").to_string();
        Row {
            icon: "user-check",
            tint: green,
            title: Marked::plain(format!("{who} {}", t("mod_log_unban_request"))).mark(&who, None),
            sub: Some({
                let review = t("unban_review").to_string();
                Marked::plain(format!("{review} →")).mark(&review, Some(green))
            }),
        }
    } else if is(&["UserTimeoutRemoved"]) {
        Row {
            icon: "hourglass",
            tint: gray,
            title: Marked::plain(target.clone().unwrap_or_else(|| actor.clone()))
                .mark(target.as_deref().unwrap_or(&actor), None),
            sub: Some(
                Marked::plain(tf("chat_modlog_timeout_removed_by", &[&actor]))
                    .mark(&actor, Some(white)),
            ),
        }
    } else if is(&["MessagePinned"]) {
        Row {
            icon: "pin",
            tint: white,
            title: acted("mod_log_pinned"),
            sub: text_at(d, &["/pinned_message/content", "/message/content"]).map(|c| {
                let who = text_at(
                    d,
                    &[
                        "/pinned_message/sender/username",
                        "/message/sender/username",
                    ],
                );
                match who {
                    Some(w) => Marked::plain(format!("{w}: {}", clip(c, 80))).mark(w, None),
                    None => Marked::plain(clip(c, 80)),
                }
            }),
        }
    } else if is(&["MessageUnpinned"]) {
        Row {
            icon: "pin-off",
            tint: gray,
            title: acted("mod_log_unpinned"),
            sub: None,
        }
    } else if is(&["MessageDeleted"]) {
        Row {
            icon: "trash-2",
            tint: red,
            title: acted("mod_log_deleted"),
            sub: text_at(
                d,
                &["/message/content", "/deleted_message/content", "/content"],
            )
            .map(|c| Marked::plain(clip(c, 80))),
        }
    } else if is(&["BannedWordAdded", "BannedWordRemoved"]) {
        let added = is(&["BannedWordAdded"]);
        Row {
            icon: if added {
                "shield-alert"
            } else {
                "shield-check"
            },
            tint: if added {
                gpui::rgb(0xffbb00).into()
            } else {
                gray
            },
            title: acted(if added {
                "mod_log_word_added"
            } else {
                "mod_log_word_removed"
            }),
            sub: text_at(d, &["/word", "/banned_word/word", "/banned_word"])
                .map(|w| Marked::plain(format!("“{w}”"))),
        }
    } else if is(&[
        "PollCreated",
        "PollCompleted",
        "PollUpdated",
        "PollCancelled",
        "PollDeleted",
    ]) {
        let (key, tint) = if is(&["PollCreated"]) {
            ("mod_log_created_poll", green)
        } else if is(&["PollCompleted", "PollUpdated"]) {
            ("mod_log_ended_poll", gray)
        } else {
            ("mod_log_cancelled_poll", red)
        };
        Row {
            icon: "vote",
            tint,
            title: acted(key),
            sub: text_at(d, &["/poll/title", "/title"]).map(|p| Marked::plain(clip(p, 80))),
        }
    } else if is(&["CategoryChanged", "CategoryUpdated"]) {
        let name = text_at(d, &["/category/name", "/new_category/name"])
            .unwrap_or("?")
            .to_string();
        Row {
            icon: "gamepad-2",
            tint: white,
            title: Marked::plain(t("mod_log_filter_category").to_string())
                .mark(&t("mod_log_filter_category"), None),
            sub: Some(
                Marked::plain(tf("chat_modlog_category_to", &[&name, &actor]))
                    .mark(&name, Some(green))
                    .mark(&actor, Some(green)),
            ),
        }
    } else if is(&["TitleUpdated", "TitleChanged", "StreamTitleUpdated"]) {
        Row {
            icon: "info",
            tint: white,
            title: acted("mod_log_changed_title"),
            sub: text_at(
                d,
                &["/title", "/stream_title", "/session_title", "/new_title"],
            )
            .map(|s| Marked::plain(clip(s, 100))),
        }
    } else if is(&["LanguageChanged", "LanguageUpdated"]) {
        Row {
            icon: "languages",
            tint: white,
            title: acted("mod_log_changed_language"),
            sub: text_at(d, &["/language", "/new_language"]).map(Marked::plain),
        }
    } else if is(&[
        "MatureContentEnabled",
        "MatureContentDisabled",
        "MatureContentUpdated",
        "MatureModeUpdated",
    ]) {
        Row {
            icon: "triangle-alert",
            tint: orange,
            title: acted("mod_log_changed_mature"),
            sub: None,
        }
    } else if is(MOD_MODES) {
        let lower = kind.to_lowercase();
        let mode = if lower.starts_with("slow") {
            Some(t("chat_mode_slow"))
        } else if lower.starts_with("followers") {
            Some(t("chat_mode_followers"))
        } else if lower.starts_with("subscribers") {
            Some(t("chat_mode_subs"))
        } else if lower.starts_with("emotes") {
            Some(t("chat_mode_emotes"))
        } else {
            None
        };
        let sub = mode.and_then(|m| {
            if lower.ends_with("enabled") {
                Some(tf("chat_mode_on", &[&m]))
            } else if lower.ends_with("disabled") {
                Some(tf("chat_mode_off", &[&m]))
            } else {
                Some(m)
            }
        });
        Row {
            icon: "message-square",
            tint: gpui::rgb(0x00cccc).into(),
            title: acted("mod_log_changed_mode"),
            sub: sub.map(|s| Marked::plain(s.to_string())),
        }
    } else {
        Row {
            icon: "info",
            tint: white,
            title: Marked::plain(format!("{actor} · {}", pretty_kind(kind))).mark(&actor, None),
            sub: None,
        }
    }
}

/// Goal events (`FollowersGoalCreated`, `KicksGoalCanceled`…): the goal's kind, what happened and where it stands.
fn goal_row(kind: &str, d: &Value) -> Option<Row> {
    let (rest, goal_kind) = [
        ("Followers", "followers"),
        ("Subscriptions", "subscriptions"),
        ("Kicks", "kicks"),
    ]
    .into_iter()
    .find_map(|(prefix, k)| kind.strip_prefix(prefix).map(|r| (r, k)))?;
    let (what, tint) = match rest {
        "GoalCreated" => ("activity_goal_created", hsla(theme::accent())),
        "GoalCanceled" => ("activity_goal_canceled", hsla(theme::dim())),
        "GoalAchieved" => ("activity_goal_achieved", hsla(theme::accent())),
        _ => return None,
    };
    let goal = d.get("goal").unwrap_or(d);
    let kind = goal
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(goal_kind);
    let num = |k: &str| goal.get(k).and_then(Value::as_i64);
    let mut sub = t(what).to_string();
    let mut progress = None;
    if let Some(target) = num("target_value").filter(|t| *t > 0) {
        let current = num("current_value").unwrap_or(0);
        let text = format!(
            "{} / {}",
            crate::format_count(current),
            crate::format_count(target)
        );
        sub = format!("{sub} · {text}");
        progress = Some(crate::format_count(current).to_string());
    }
    let mut sub = Marked::plain(sub);
    if let Some(p) = progress {
        sub = sub.mark(&p, Some(hsla(theme::accent())));
    }
    Some(Row {
        icon: match kind {
            "followers" => "heart",
            "subscriptions" => "star",
            _ => "kicks",
        },
        tint,
        title: Marked::plain(crate::chat::goals::kind_label(kind).to_string()),
        sub: Some(sub),
    })
}

fn activity_row(e: &FeedEntry) -> Row {
    let d = &e.data;
    let user = text_at(d, &["/user/username", "/sender/username", "/username"])
        .map(str::to_string)
        .unwrap_or_else(|| t("unknown").to_string());
    let green = hsla(theme::accent());
    let kind = e.kind.as_str();
    let is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(kind));
    let named = |key: &str| Marked::plain(format!("{user} {}", t(key))).mark(&user, None);
    let months = || {
        d.pointer("/subscription/total")
            .or_else(|| d.pointer("/total"))
            .and_then(Value::as_i64)
            .unwrap_or(1)
            .max(1)
    };
    if is(&["FollowerAdded"]) {
        Row {
            icon: "heart",
            tint: hsla(theme::live()),
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(t("activity_feed_followed").to_string())),
        }
    } else if is(&["FollowerDeleted"]) {
        Row {
            icon: "heart-off",
            tint: hsla(theme::dim()),
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(t("activity_feed_unfollowed").to_string())),
        }
    } else if let Some(row) = goal_row(kind, d) {
        row
    } else if is(&["FirstTimeChatter"]) {
        Row {
            icon: "message-circle",
            tint: hsla(theme::info()),
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(t("activity_feed_first_chat").to_string())),
        }
    } else if is(&["KicksGifted"]) {
        let amount = d
            .pointer("/gift/amount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let text = tf("activity_feed_kicks", &[&amount]).to_string();
        let message = text_at(d, &["/message"]).map(|m| clip(m, 160));
        let sub = match message {
            Some(m) => format!("{text} · {m}"),
            None => text,
        };
        Row {
            icon: "kicks",
            tint: green,
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(sub).mark(&amount.to_string(), Some(green))),
        }
    } else if is(&["SubscriptionNew", "SubscriptionCreated"]) {
        Row {
            icon: "party-popper",
            tint: green,
            title: named("activity_feed_subscribed"),
            sub: None,
        }
    } else if is(&["SubscriptionRenewed"]) {
        let n = months();
        let text = tf(
            if n == 1 {
                "activity_feed_months"
            } else {
                "activity_feed_months_plural"
            },
            &[&n],
        );
        Row {
            icon: "party-popper",
            tint: green,
            title: named("activity_feed_resubscribed"),
            sub: Some(Marked::plain(text.to_string()).mark(&n.to_string(), Some(green))),
        }
    } else if is(&["CelebrationConsumed"]) {
        let n = months();
        let text = tf(
            if n == 1 {
                "activity_feed_celebrates"
            } else {
                "activity_feed_celebrates_plural"
            },
            &[&n],
        );
        Row {
            icon: "party-popper",
            tint: green,
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(text.to_string()).mark(&n.to_string(), Some(green))),
        }
    } else if is(&["GiftedSubscriptions", "SubscriptionGifted"]) {
        let n = d
            .pointer("/gifted_usernames")
            .or_else(|| d.pointer("/gifted_users"))
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        let sub = (n > 1).then(|| {
            let n = n.to_string();
            Marked::plain(format!("× {n}")).mark(&n, Some(gpui::rgb(0xaa55ff).into()))
        });
        Row {
            icon: "gift",
            tint: gpui::rgb(0xaa55ff).into(),
            title: named("activity_feed_gifted_sub"),
            sub,
        }
    } else if is(&["RedeemedReward"]) {
        let title = text_at(
            d,
            &["/reward/reward_title", "/reward/title", "/reward_title"],
        )
        .unwrap_or("")
        .to_string();
        let line = format!("{user} {} “{title}”", t("activity_feed_redeemed"));
        Row {
            icon: "points",
            tint: gpui::rgb(0xffbb33).into(),
            title: Marked::plain(line).mark(&user, None).mark(&title, None),
            sub: text_at(d, &["/reward/user_input", "/user_input"])
                .map(|i| Marked::plain(clip(i, 160))),
        }
    } else if is(&[
        "HostStart",
        "HostBegin",
        "HostEnd",
        "HostStop",
        "HostReceived",
    ]) {
        let host = text_at(
            d,
            &["/host/user/username", "/host/username", "/hoster/username"],
        )
        .map(str::to_string)
        .unwrap_or_else(|| user.clone());
        let viewers = d
            .pointer("/host/viewers_count")
            .or_else(|| d.pointer("/number_viewers"))
            .or_else(|| d.pointer("/viewers"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let text = if viewers > 0 {
            tf("chat_sys_host_viewers", &[&host, &viewers])
        } else {
            tf("chat_sys_host", &[&host])
        };
        Row {
            icon: "radio",
            tint: hsla(theme::info()),
            title: Marked::plain(text.to_string()).mark(&host, None),
            sub: None,
        }
    } else {
        let icon = if kind.to_lowercase().contains("goal") {
            "target"
        } else {
            "info"
        };
        Row {
            icon,
            tint: hsla(theme::text()),
            title: Marked::plain(user.clone()).mark(&user, None),
            sub: Some(Marked::plain(pretty_kind(kind))),
        }
    }
}

impl ChatPanel {
    fn feed_shown(&self, which: Sheet, kind: &str) -> bool {
        if which == Sheet::ModLog {
            category_of(MODLOG, kind).is_none_or(|c| !self.extras.modlog_off.contains(c))
        } else {
            match category_of(ACTIVITY, kind) {
                None => true,
                Some("unfollows") => self.extras.activity_unfollows,
                Some(c) => !self.extras.activity_off.contains(c),
            }
        }
    }

    /// Every category of the feed shown.
    fn feed_all_on(&self, modlog: bool) -> bool {
        if modlog {
            self.extras.modlog_off.is_empty()
        } else {
            ACTIVITY
                .iter()
                .all(|(k, _, _)| *k == "unfollows" || !self.extras.activity_off.contains(k))
        }
    }

    fn feed_cat_on(&self, modlog: bool, key: &str) -> bool {
        if modlog {
            !self.extras.modlog_off.contains(key)
        } else if key == "unfollows" {
            self.extras.activity_unfollows
        } else {
            !self.extras.activity_off.contains(key)
        }
    }

    /// "All": every category on, or (all on) every one off.
    fn toggle_feed_all(&mut self, modlog: bool) {
        let all_on = self.feed_all_on(modlog);
        let x = &mut self.extras;
        if modlog {
            if all_on {
                x.modlog_off = MODLOG.iter().map(|(k, _, _)| *k).collect();
            } else {
                x.modlog_off.clear();
            }
        } else if all_on {
            x.activity_off = ACTIVITY
                .iter()
                .map(|(k, _, _)| *k)
                .filter(|k| *k != "unfollows")
                .collect();
        } else {
            x.activity_off.clear();
        }
    }

    fn toggle_feed_cat(&mut self, modlog: bool, key: &'static str) {
        let x = &mut self.extras;
        let set = if modlog {
            &mut x.modlog_off
        } else if key == "unfollows" {
            x.activity_unfollows = !x.activity_unfollows;
            return;
        } else {
            &mut x.activity_off
        };
        if !set.remove(key) {
            set.insert(key);
        }
    }

    /// The feed's filter: one button whose menu ticks the categories.
    fn feed_filter(&self, which: Sheet, cx: &mut Context<Self>) -> impl IntoElement {
        let modlog = which == Sheet::ModLog;
        let table = if modlog { MODLOG } else { ACTIVITY };
        let on = table
            .iter()
            .filter(|(k, _, _)| self.feed_cat_on(modlog, k))
            .count();
        // Just the icon while everything shows; how many categories show when filtered.
        let label = if self.feed_all_on(modlog) {
            SharedString::default()
        } else {
            SharedString::from(format!("{on}/{}", table.len()))
        };
        let panel = cx.weak_entity();
        let filtered = !label.is_empty();
        let menu = super::sheets::icon_picker(
            ("feed-filter", modlog as usize),
            "sliders-horizontal",
            label,
            filtered,
            t("chat_filter"),
            move |mut menu, _, cx| {
                let Some(chat) = panel.upgrade() else {
                    return menu;
                };
                let p = chat.read(cx);
                let all_on = p.feed_all_on(modlog);
                let states: Vec<bool> = table
                    .iter()
                    .map(|(k, _, _)| p.feed_cat_on(modlog, k))
                    .collect();
                let c = chat.downgrade();
                menu = menu.item(
                    gpui_component::menu::PopupMenuItem::new(t(if modlog {
                        "chat_filter_all"
                    } else {
                        "activity_filter_all"
                    }))
                    .checked(all_on)
                    .on_click(move |_, _, cx| {
                        let _ = c.update(cx, |p, cx| {
                            p.toggle_feed_all(modlog);
                            cx.notify();
                        });
                    }),
                );
                menu = menu.separator();
                for ((key, label, _), on) in table.iter().zip(states) {
                    let (key, c) = (*key, chat.downgrade());
                    menu = menu.item(
                        gpui_component::menu::PopupMenuItem::new(t(label))
                            .checked(on)
                            .on_click(move |_, _, cx| {
                                let _ = c.update(cx, |p, cx| {
                                    p.toggle_feed_cat(modlog, key);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            },
        );
        menu
    }

    /// A feed's title bar extras: how many show (once loaded) and the filter.
    pub(super) fn feed_head(&self, which: Sheet, cx: &mut Context<Self>) -> gpui::Div {
        let load = if which == Sheet::ModLog {
            &self.modlog
        } else {
            &self.activity
        };
        let shown = match load {
            Load::Ready(entries) => Some(
                entries
                    .iter()
                    .filter(|e| self.feed_shown(which, &e.kind))
                    .count(),
            ),
            _ => None,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .children(shown.map(super::sheets::count_badge))
            .child(self.feed_filter(which, cx))
    }

    pub(super) fn feed_sheet(&mut self, which: Sheet, cx: &mut Context<Self>) -> gpui::AnyElement {
        let panel = cx.weak_entity();
        let modlog = which == Sheet::ModLog;
        let load = if modlog { &self.modlog } else { &self.activity };
        let entries: Vec<FeedEntry> = match load {
            Load::Ready(entries) => entries
                .iter()
                .filter(|e| self.feed_shown(which, &e.kind))
                .cloned()
                .collect(),
            Load::Failed(e) => {
                let what = t(if modlog {
                    "mod_log_load_error"
                } else {
                    "activity_feed_load_error"
                });
                return failed(format!("{what}: {e}"));
            }
            _ => return loading_rows("feed-load", 6),
        };
        let total = match load {
            Load::Ready(all) => all.len(),
            _ => 0,
        };
        let mut col = div().flex().flex_col().gap(px(theme::S2));
        if entries.is_empty() {
            let text = if total > 0 {
                t("active_chatters_no_results")
            } else {
                t(if modlog {
                    "mod_log_empty"
                } else {
                    "activity_feed_empty"
                })
            };
            return col
                .child(empty_state(
                    if modlog { "history" } else { "activity" },
                    text,
                ))
                .into_any_element();
        }
        let slot = usize::from(modlog);
        let limit = self.feed_limit[slot];
        let mut list = div().flex().flex_col().gap(px(2.));
        for (i, entry) in entries.iter().take(limit).enumerate() {
            let row = if modlog {
                mod_row(entry)
            } else {
                activity_row(entry)
            };
            let mut users = Vec::new();
            usernames(&entry.data, &mut users);
            let when = entry
                .created_at
                .as_deref()
                .map(crate::ui::cards::ago)
                .unwrap_or_default();
            // An unban request: a click opens it in the unban requests' window.
            let appeal = (modlog && entry.kind.eq_ignore_ascii_case(UNBAN_REQUEST)).then(|| {
                (
                    text_at(&entry.data, &["/request_id"]).unwrap_or_default().to_string(),
                    text_at(&entry.data, &["/user/username"]).unwrap_or_default().to_string(),
                )
            });
            list = list.child(
                div()
                    .id(("feed-row", i))
                    .when_some(appeal, |d, (request, user)| {
                        d.cursor_pointer().on_click(cx.listener(
                            move |panel, _: &gpui::ClickEvent, _, cx| {
                                panel.open_unban_request(&request, &user, cx)
                            },
                        ))
                    })
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px(px(theme::S2))
                    .py(px(7.))
                    .rounded(px(theme::R_SM))
                    .hover(|s| s.bg(theme::hover()))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(px(18.))
                            .child(ui::icon(row.icon, 15.).text_color(row.tint)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme::text())
                                    .line_height(px(19.))
                                    .child(row.title.render_linked(
                                        theme::text().into(),
                                        ("feed-title", i),
                                        &users,
                                        panel.clone(),
                                    )),
                            )
                            .children(row.sub.map(|s| {
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .line_height(px(16.))
                                    .child(s.render_linked(
                                        theme::muted().into(),
                                        ("feed-sub", i),
                                        &users,
                                        panel.clone(),
                                    ))
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .pt(px(2.))
                            .text_xs()
                            .text_color(theme::dim())
                            .child(SharedString::from(when)),
                    ),
            );
        }
        col = col.child(list);
        if entries.len() > limit {
            col = col.child(
                div().flex().justify_center().pt(px(theme::S2)).child(
                    widgets::button_icon(
                        if modlog { "modlog-more" } else { "activity-more" },
                        Some("chevron-down"),
                        txf!(
                            "chat_show_more_n",
                            "Show more (%d)",
                            (entries.len() - limit) as i64
                        ),
                    )
                    .h(px(30.))
                    .text_xs()
                    .on_click(cx.listener(move |panel, _: &gpui::ClickEvent, _, cx| {
                        panel.feed_limit[slot] += super::FEED_PAGE;
                        cx.notify();
                    })),
                ),
            );
        }
        col.into_any_element()
    }
}
