//! A channel's follower / subscription / Kicks goals, as Kick shows them. One app-wide store by channel: loaded
//! when a view needs it (again after a minute) and moved by the chat's realtime `Goal*Event`s.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui::AnimationExt as _;
use gpui::{
    AnyElement, App, Div, FontWeight, ObjectFit, ParentElement, SharedString, Styled, div, img,
    prelude::*, px, relative,
};
use kciktv_core::api_chat::ChannelGoal;

use crate::system::i18n::{t, tf};
use crate::{system::rt, ui::theme, ui};

/// How long fetched goals count as fresh (the realtime events keep them moving meanwhile).
const FRESH: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Entry {
    goals: Vec<ChannelGoal>,
    fetched: Option<Instant>,
    loading: bool,
}

/// Each channel's first-month subscriber badge (by channel id), the icon of its subscriber goals.
static SUB_BADGES: LazyLock<Mutex<HashMap<i64, String>>> = LazyLock::new(Default::default);

/// Remembers a channel's first-month subscriber badge (`None`: it has none, Kick's default is drawn).
pub fn set_sub_badge(channel_id: i64, url: Option<String>) {
    let mut badges = SUB_BADGES.lock().unwrap_or_else(|e| e.into_inner());
    match url.filter(|u| !u.is_empty()) {
        Some(url) => badges.insert(channel_id, url),
        None => badges.remove(&channel_id),
    };
}

/// A goal's icon: Kick's Kicks gem, the channel's subscriber badge (or Kick's default one), a heart.
fn goal_icon(goal: &ChannelGoal, size: f32, cx: &mut App) -> AnyElement {
    match goal.kind.as_str() {
        "kicks" => ui::kicks(size).into_any_element(),
        "subscriptions" => {
            let url = SUB_BADGES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&goal.channel_id)
                .cloned();
            crate::chat::badges::badge("subscriber", None, url.as_deref(), px(size), cx)
                .unwrap_or_else(|| div().into_any_element())
        }
        _ => ui::icon("heart", size)
            .text_color(theme::accent())
            .into_any_element(),
    }
}

static STORE: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(Default::default);

fn key(slug: &str) -> String {
    slug.trim().to_ascii_lowercase()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn ms(iso: &Option<String>) -> Option<i64> {
    iso.as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.timestamp_millis())
}

/// Whether the channel shows `goal` now, as Kick decides: `active`, not past its end date, not reached.
pub fn shown(goal: &ChannelGoal, now_ms: i64) -> bool {
    goal.status == "active"
        && ms(&goal.end_date).is_none_or(|end| now_ms < end)
        && ms(&goal.achieved_at).is_none_or(|at| now_ms < at)
}

fn order(kind: &str) -> u8 {
    match kind {
        "subscriptions" => 0,
        "followers" => 1,
        _ => 2,
    }
}

/// The goals `slug` shows now, fetched in the background when missing or stale (windows redraw when they come).
pub fn visible(slug: &str, cx: &mut App) -> Vec<ChannelGoal> {
    if slug.trim().is_empty() {
        return Vec::new();
    }
    ensure(slug, cx);
    let now = now_ms();
    let mut list: Vec<ChannelGoal> = STORE
        .lock()
        .ok()
        .and_then(|s| s.get(&key(slug)).map(|e| e.goals.clone()))
        .unwrap_or_default()
        .into_iter()
        .filter(|g| shown(g, now))
        .collect();
    list.sort_by_key(|g| order(&g.kind));
    list
}

fn ensure(slug: &str, cx: &mut App) {
    let k = key(slug);
    {
        let Ok(mut store) = STORE.lock() else { return };
        let entry = store.entry(k.clone()).or_default();
        if entry.loading || entry.fetched.is_some_and(|at| at.elapsed() < FRESH) {
            return;
        }
        entry.loading = true;
    }
    let fetch = {
        let slug = k.clone();
        rt::spawn(async move { rt::api().channel_goals(&slug).await })
    };
    cx.spawn(async move |cx| {
        let result = fetch.await;
        if let Ok(mut store) = STORE.lock() {
            let entry = store.entry(k).or_default();
            entry.loading = false;
            entry.fetched = Some(Instant::now());
            if let Some(Ok(goals)) = result {
                entry.goals = goals;
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// Sets `slug`'s goals (a fresh fetch from elsewhere).
pub fn set(slug: &str, goals: Vec<ChannelGoal>) {
    if let Ok(mut store) = STORE.lock() {
        let entry = store.entry(key(slug)).or_default();
        entry.goals = goals;
        entry.fetched = Some(Instant::now());
    }
}

/// A realtime update of one goal. True when the channel didn't show it before and shows it now (a new goal).
pub fn apply(slug: &str, goal: ChannelGoal) -> bool {
    let Ok(mut store) = STORE.lock() else {
        return false;
    };
    let entry = store.entry(key(slug)).or_default();
    let now = now_ms();
    let was = entry.goals.iter().any(|g| g.id == goal.id && shown(g, now));
    let is = shown(&goal, now);
    entry.goals.retain(|g| g.id != goal.id);
    entry.goals.push(goal);
    is && !was
}

/// A goal emote's picture. Kick's own ones are paths (`chnl-goal-emotes/1`), channel emotes ids.
pub fn emote_url(id: &str) -> SharedString {
    let id = id.trim().trim_matches('/');
    if id.contains('/') {
        // Only a plain path (no `..`, no query): it goes into Kick's file host's URL.
        let plain = id.split('/').all(|p| {
            !p.is_empty()
                && p != ".."
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        });
        if plain {
            return format!("https://files.kick.com/{id}/fullsize").into();
        }
        return SharedString::default();
    }
    format!("https://files.kick.com/emotes/{id}/fullsize").into()
}

/// "Follower goal" and such: what the goal counts.
pub fn kind_label(kind: &str) -> SharedString {
    match kind {
        "followers" => t("goal_kind_followers"),
        "subscriptions" => t("goal_kind_subscriptions"),
        _ => t("goal_kind_kicks"),
    }
}

/// The headline, as Kick words it: what's left ("84 more followers to reach the goal!") or that it's reached.
fn headline(goal: &ChannelGoal) -> SharedString {
    if goal.achieved() {
        return t("goal_reached");
    }
    let left = goal.remaining();
    match goal.kind.as_str() {
        "followers" => tf("goal_left_followers", &[&left]),
        "subscriptions" => tf("goal_left_subscriptions", &[&left]),
        _ => tf("goal_left_kicks", &[&left]),
    }
}

/// "Ends 31 Dec" for a goal with an end date.
fn ends(goal: &ChannelGoal) -> Option<SharedString> {
    let at = goal
        .end_date
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())?
        .with_timezone(&chrono::Local);
    Some(tf("goal_ends", &[&at.format("%d.%m.%Y")]))
}

fn fraction(goal: &ChannelGoal) -> f32 {
    if goal.target_value <= 0 {
        return 0.;
    }
    (goal.current_value as f32 / goal.target_value as f32).clamp(0., 1.)
}

/// "116 / 200", the reached part in the accent.
fn count(goal: &ChannelGoal) -> Div {
    div()
        .flex()
        .flex_none()
        .items_baseline()
        .gap(px(4.))
        .child(
            div()
                .text_color(theme::accent())
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(goal.current_value.to_string())),
        )
        .child(
            div()
                .text_color(theme::muted())
                .child(SharedString::from(format!("/ {}", goal.target_value))),
        )
}

/// Light stripes leaning right across the reached part, moving along `t` (0..1) of a period.
fn stripes(t: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let h = bounds.size.height;
            let period = px(18.);
            let width = px(8.);
            let mut x = bounds.left() - h - period + period * t;
            while x < bounds.right() {
                let mut path = gpui::PathBuilder::fill();
                path.move_to(gpui::point(x, bounds.bottom()));
                path.line_to(gpui::point(x + width, bounds.bottom()));
                path.line_to(gpui::point(x + width + h, bounds.top()));
                path.line_to(gpui::point(x + h, bounds.top()));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, gpui::hsla(0., 0., 1., 0.34));
                }
                x += period;
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The progress bar: a track, the reached part (striped, the stripes moving), the goal's emote riding its tip.
fn bar(id: SharedString, goal: &ChannelGoal, height: f32, emote: f32, cx: &mut App) -> Div {
    let part = fraction(goal);
    let fill = div()
        .relative()
        .h_full()
        .w(relative(part))
        .min_w(px(height))
        .rounded_full()
        .overflow_hidden()
        .bg(theme::accent())
        .with_animation(
            SharedString::from(format!("{id}-stripes")),
            gpui::Animation::new(Duration::from_millis(900)).repeat(),
            |d, t| d.child(stripes(t)),
        );
    // Through the app's picture cache (GPUI fetches no URLs itself here); drawn once it has arrived.
    let picture = goal
        .progress_bar_emoji_id
        .as_deref()
        .map(emote_url)
        .filter(|u| !u.is_empty())
        .and_then(|u| crate::ui::images::still(&u, emote, cx));
    let track = div()
        .relative()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(theme::ink(0.08))
        .child(fill);
    // The emote over the tip of the reached part (its centre on it): a round knob with an accent ring, so square
    // pictures and transparent emotes alike sit on the bar the same way.
    let ring = (emote / 12.).clamp(1.5, 2.5);
    let tip = picture.map(|picture| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(relative(part))
            .child(
                div()
                    .absolute()
                    .right(px(-emote / 2.))
                    .top(px((height - emote) / 2.))
                    .size(px(emote))
                    .rounded_full()
                    .border(px(ring))
                    .border_color(theme::accent())
                    .bg(theme::bg())
                    .shadow_sm()
                    .child(
                        img(picture)
                            .id(id)
                            .size_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    ),
            )
    });
    div()
        .w_full()
        .py(px(((emote - height) / 2.).max(0.)))
        .pr(px(emote / 2.))
        .child(div().relative().w_full().child(track).children(tip))
}

/// A goal on the channel's About: the headline (and end date), the bar with its emote, the count.
pub fn panel(goal: &ChannelGoal, cx: &mut App) -> Div {
    theme::glass_card_r(theme::R_PANEL)
        .flex()
        .flex_col()
        .gap(px(theme::S3))
        .p(px(theme::S4))
        .child(
            div().flex().items_start().gap(px(theme::S3)).child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .whitespace_normal()
                            .child(headline(goal)),
                    )
                    .when_some(ends(goal), |d, e| {
                        d.child(div().text_xs().text_color(theme::muted()).child(e))
                    }),
            ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S4))
                .child(div().flex_1().min_w_0().child(bar(
                    format!("goal-emote-{}", goal.id).into(),
                    goal,
                    18.,
                    34.,
                    cx,
                )))
                .child(count(goal).text_sm()),
        )
}

/// A goal in the chat's live strip: what it counts, the count, a thin bar.
pub fn row(goal: &ChannelGoal, cx: &mut App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_xs()
                .child(div().flex_none().child(goal_icon(goal, 14., cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if goal.achieved() {
                            t("goal_reached")
                        } else {
                            kind_label(&goal.kind)
                        }),
                )
                .child(count(goal)),
        )
        .child(bar(
            format!("goal-row-emote-{}", goal.id).into(),
            goal,
            6.,
            18.,
            cx,
        ))
}

/// "Followers" and such, short: the label of a goal on one line with its bar.
fn kind_short(kind: &str) -> SharedString {
    t(match kind {
        "followers" => "goal_short_followers",
        "subscriptions" => "goal_short_subscriptions",
        _ => "goal_short_kicks",
    })
}

/// One goal on one line: what it counts, the bar with its emote, the count (compact: "116 / 200", "0 / 50K").
fn line(goal: &ChannelGoal, cx: &mut App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .text_xs()
        .child(div().flex_none().child(goal_icon(goal, 14., cx)))
        .child(
            div()
                .flex_none()
                .w(px(58.))
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(kind_short(&goal.kind)),
        )
        .child(div().flex_1().min_w(px(40.)).child(bar(
            format!("goal-line-emote-{}", goal.id).into(),
            goal,
            6.,
            18.,
            cx,
        )))
        .child(
            div()
                .flex()
                .flex_none()
                .items_baseline()
                .gap(px(3.))
                .child(
                    div()
                        .text_color(theme::accent())
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(short(goal.current_value))),
                )
                .child(
                    div()
                        .text_color(theme::muted())
                        .child(SharedString::from(format!(
                            "/ {}",
                            short(goal.target_value)
                        ))),
                ),
        )
}

/// 950 → "950", 5000 → "5K", 12_500 → "12.5K", 1_000_000 → "1M".
fn short(n: i64) -> String {
    let scaled = |v: f64, unit: &str| {
        let text = format!("{v:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    match n {
        n if n >= 1_000_000 => scaled(n as f64 / 1_000_000., "M"),
        n if n >= 1_000 => scaled(n as f64 / 1_000., "K"),
        n => n.to_string(),
    }
}

/// The channel's goals beside its bar on the watch page: one card, a line each, as tall as the bar.
pub fn stack(goals: &[ChannelGoal], cx: &mut App) -> Div {
    let mut card = theme::glass_card_r(theme::R_PANEL)
        .flex()
        .flex_col()
        .flex_none()
        .justify_center()
        .gap(px(8.))
        .w(px(STACK_W))
        .px(px(theme::S4))
        .py(px(10.));
    for goal in goals {
        card = card.child(line(goal, cx));
    }
    card
}

/// The width of [`stack`].
pub const STACK_W: f32 = 320.;

/// The channel's goals under its bar when there's no room beside it: one card, the lines side by side.
pub fn strip(goals: &[ChannelGoal], cx: &mut App) -> Div {
    let mut card = theme::glass_card_r(theme::R_PANEL)
        .flex()
        .items_center()
        .gap(px(20.))
        .w_full()
        .px(px(theme::S4))
        .py(px(10.));
    for goal in goals {
        card = card.child(div().flex_1().min_w_0().child(line(goal, cx)));
    }
    card
}
