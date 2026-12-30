//! The daily reward: a top bar gift button lit when a reward is claimable, the challenges popover and the
//! claim roulette (Android's), plus small pieces shared with the account popup, drops and collectibles.

use crate::system::i18n::{t, tf};
use crate::root::{Root, Route, go};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Corner, Div, FontWeight, IntoElement, ObjectFit,
    ParentElement, Rgba, SharedString, Styled, Transformation, WeakEntity, div, img, prelude::*,
    px, radians, rgb,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::popover::Popover;
use kciktv_core::api_gamification::{ChallengeWinner, DailyChallenge, RouletteItem};
use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(5 * 60);

// The roulette over the whole window (Android's `RouletteOverlay`).
const SPIN: Duration = Duration::from_millis(5200);
/// From the reel's stop to the overlay's close: the winner's showcase.
const SHOWN: Duration = Duration::from_millis(3000);
const FADE_MS: f32 = 350.;
/// Card art is 128x169: the reel keeps that shape.
const REEL_ITEM_W: f32 = 128.;
const REEL_ITEM_H: f32 = 169.;
const REEL_PITCH: f32 = REEL_ITEM_W + 14.;
/// The candidates repeat for a long run, landing on a copy of the winner in repeat [`REEL_LANDING`].
const REEL_REPEATS: usize = 4;
const REEL_LANDING: usize = 2;
/// The card under the pointer swells to MAX, its neighbours sit at MIN.
const REEL_MIN_SCALE: f32 = 0.76;
const REEL_MAX_SCALE: f32 = 1.18;
/// How much the winner grows when pulled to the centre and shown off.
const SHOWCASE_SCALE: f32 = 1.4;

/// 95 → "1h 35m"; 40 → "40m" (localized).
pub fn fmt_minutes(minutes: i64) -> SharedString {
    crate::system::i18n::minutes_short(minutes)
}

/// Seconds as "3d 4h", "5h 12m" or "8m" (localized).
pub fn fmt_span(secs: i64) -> SharedString {
    crate::system::i18n::duration_short(secs)
}

/// A card rarity's name in the UI language.
pub fn rarity_name(rarity: &str) -> SharedString {
    let key = match rarity.to_ascii_lowercase().as_str() {
        "common" => "rarity_common",
        "uncommon" => "rarity_uncommon",
        "rare" => "rarity_rare",
        "epic" => "rarity_epic",
        "legendary" => "rarity_legendary",
        "mythic" | "mythical" => "rarity_mythic",
        _ => return capitalize(rarity).into(),
    };
    t(key)
}

/// Seconds from now until an RFC 3339 time (negative once passed).
pub fn secs_until(time: Option<&str>) -> Option<i64> {
    let t = chrono::DateTime::parse_from_rfc3339(time?.trim()).ok()?;
    Some(t.timestamp() - chrono::Utc::now().timestamp())
}

/// The day of an RFC 3339 time, as `2026-10-06`.
pub fn day_of(time: Option<&str>) -> String {
    time.and_then(|t| t.get(..10))
        .unwrap_or_default()
        .to_string()
}

pub fn rarity_color(rarity: &str) -> Rgba {
    match rarity.to_ascii_lowercase().as_str() {
        "uncommon" => rgb(0x53fc18),
        "rare" => rgb(0x3b9cff),
        "epic" => rgb(0xb469ff),
        "legendary" => rgb(0xffa41b),
        "mythic" | "mythical" => rgb(0xff4d6d),
        _ => theme::muted(),
    }
}

pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A glass progress bar, `value` 0..=1, with a glowing Kick-green fill (account level, rewards, drops).
pub fn accent_bar(value: f32, height: f32) -> Div {
    let value = value.clamp(0., 1.);
    div()
        .w_full()
        .h(px(height))
        .flex_none()
        .rounded_full()
        .bg(theme::alpha(0x000000, 0.3))
        .when(value > 0., |d| {
            d.child(
                div()
                    .h_full()
                    .w(gpui::relative(value.max(0.02)))
                    .rounded_full()
                    .bg(theme::accent()),
            )
        })
}

/// A flat block inside a card (stats, odds, rewards): a faint solid fill and a thin edge.
pub fn tile(radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .bg(theme::ink(0.035))
        .border_1()
        .border_color(theme::edge())
}

#[derive(Default)]
struct Rewards {
    epoch: Option<u64>,
    fetched_at: Option<Instant>,
    loading: bool,
    challenges: Vec<DailyChallenge>,
    error: Option<String>,
    claiming: Option<String>,
    claim_error: Option<String>,
    /// The roulette of the claim just made, while it spins.
    spin: Option<Spin>,
}

/// A spinning roulette: the reel's card pictures, where it lands, and since when.
struct Spin {
    challenge_id: String,
    reel: Vec<Option<String>>,
    winner: ChallengeWinner,
    target: usize,
    /// Off the winner's centre by this much (never dead on it, as on Android).
    jitter: f32,
    started: Instant,
}

impl Spin {
    fn new(
        challenge_id: String,
        roulette: &[RouletteItem],
        winner: &ChallengeWinner,
    ) -> Option<Spin> {
        if roulette.is_empty() {
            return None;
        }
        let offset = winner
            .id
            .as_deref()
            .and_then(|id| roulette.iter().position(|r| r.id == id))
            .unwrap_or(0);
        // Small webp copies from the CDN (card art is 128 px wide), not the full-size PNGs.
        let reel = (0..REEL_REPEATS)
            .flat_map(|_| {
                roulette.iter().map(|r| {
                    r.item_url
                        .as_deref()
                        .filter(|u| !u.is_empty())
                        .map(|u| kciktv_core::format::cdn_sized(u, 128, 75))
                })
            })
            .collect();
        // A cheap random side and distance: the clock's sub-second nanoseconds.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let fraction = 0.18 + (nanos % 1000) as f32 / 1000. * 0.22;
        let sign = if nanos % 2 == 0 { 1. } else { -1. };
        Some(Spin {
            challenge_id,
            reel,
            winner: ChallengeWinner {
                card_url: winner
                    .card_url
                    .as_deref()
                    .map(|u| kciktv_core::format::cdn_sized(u, 256, 80)),
                ..winner.clone()
            },
            target: roulette.len() * REEL_LANDING + offset,
            jitter: sign * REEL_ITEM_W * fraction,
            started: Instant::now(),
        })
    }

    fn done(&self) -> bool {
        self.started.elapsed() >= SPIN + SHOWN
    }

    /// The pointer's position in px along the strip: from the second card, easing onto the target with a long
    /// tail like Android's path interpolator.
    fn pointer(&self) -> f32 {
        let t = (self.started.elapsed().as_secs_f32() / SPIN.as_secs_f32()).clamp(0., 1.);
        let eased = 1. - (1. - t).powi(5);
        let start = REEL_PITCH * 1.5;
        let end = self.target as f32 * REEL_PITCH + REEL_PITCH / 2. - self.jitter;
        start + (end - start) * eased
    }
}

/// The roulette of `challenge_id` is still spinning (or resting on the winner).
fn spinning(challenge_id: &str) -> bool {
    REWARDS
        .read()
        .unwrap()
        .spin
        .as_ref()
        .is_some_and(|s| s.challenge_id == challenge_id && !s.done())
}

fn skip_spin(cx: &mut App) {
    {
        let mut r = REWARDS.write().unwrap();
        match r.spin.as_mut() {
            Some(s) if s.started.elapsed() < SPIN => s.started = Instant::now() - SPIN,
            _ => r.spin = None,
        }
    }
    cx.refresh_windows();
}

/// One card of the reel or the winner, its picture filling a rounded frame.
fn reel_card(url: Option<&str>, w: f32, h: f32, edge: gpui::Hsla, cx: &mut App) -> Div {
    let card = div()
        .w(px(w))
        .h(px(h))
        .rounded(px(10.))
        .overflow_hidden()
        .bg(theme::alpha(0x000000, 0.35))
        .border_2()
        .border_color(edge);
    match url.and_then(|u| crate::ui::images::get(u, cx)) {
        Some(image) => card.child(img(image).size_full().object_fit(ObjectFit::Fill)),
        None => card,
    }
}

/// The full-window roulette while a claim plays out (drawn above popovers); a click skips ahead. Requests frames
/// only while running and builds only the on-screen cards.
pub fn overlay(window: &mut gpui::Window, cx: &mut App) -> Option<AnyElement> {
    let (reel, pointer, jitter, winner, elapsed) = {
        let r = REWARDS.read().unwrap();
        let s = r.spin.as_ref().filter(|s| !s.done())?;
        (
            s.reel.clone(),
            s.pointer(),
            s.jitter,
            s.winner.clone(),
            s.started.elapsed().as_secs_f32() * 1000.,
        )
    };
    window.request_animation_frame();
    let spin_ms = SPIN.as_secs_f32() * 1000.;
    let total_ms = spin_ms + SHOWN.as_secs_f32() * 1000.;
    let alpha = (elapsed / 250.)
        .min(1.)
        .min(((total_ms - elapsed) / FADE_MS).clamp(0., 1.));
    let size = window.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    let (mid_x, mid_y) = (vw / 2., vh / 2.);
    let tint = theme::accent();

    let mut layer = div()
        .id("reward-roulette")
        .absolute()
        .inset_0()
        .occlude()
        .cursor_pointer()
        .bg(theme::alpha(0x000000, 0.84 * alpha))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
            skip_spin(cx);
        });

    // The reel fades out once the winner takes over.
    let reel_alpha = alpha * (1. - ((elapsed - spin_ms - 120.) / 260.).clamp(0., 1.));
    if reel_alpha > 0.01 {
        for (i, url) in reel.iter().enumerate() {
            let center = mid_x + i as f32 * REEL_PITCH + REEL_PITCH / 2. - pointer;
            if center < -REEL_PITCH || center > vw + REEL_PITCH {
                continue;
            }
            let distance = (center - mid_x).abs();
            let k = (1. - distance / REEL_PITCH).clamp(0., 1.);
            let scale = REEL_MIN_SCALE + (REEL_MAX_SCALE - REEL_MIN_SCALE) * k * k * (3. - 2. * k);
            let (w, h) = (REEL_ITEM_W * scale, REEL_ITEM_H * scale);
            let edge_fade = 1. - (distance / mid_x.max(1.)).min(1.) * 0.7;
            let edge = if k > 0.5 { tint.into() } else { theme::edge() };
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(center - w / 2.))
                    .top(px(mid_y - h / 2.))
                    .opacity(reel_alpha * edge_fade)
                    .child(reel_card(url.as_deref(), w, h, edge, cx)),
            );
        }
        // The pointer: a short bar above and below the reel.
        let reach = REEL_ITEM_H * REEL_MAX_SCALE / 2. + 10.;
        for top in [mid_y - reach - 16., mid_y + reach] {
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(mid_x - 2.))
                    .top(px(top))
                    .w(px(4.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(tint)
                    .opacity(reel_alpha),
            );
        }
    }

    // The winner moves to the middle, growing and turning a full round (a squash: GPUI has no 3D), then a light
    // runs over it.
    let shown = elapsed - spin_ms;
    if shown >= 0. {
        let appear = (shown / 220.).min(1.);
        let turn = ((shown - 180.) / 760.).clamp(0., 1.);
        let eased = 1. - (1. - turn).powf(2.4);
        let grow = REEL_MAX_SCALE * (1. + (SHOWCASE_SCALE - 1.) * eased);
        let (w, h) = (REEL_ITEM_W * grow, REEL_ITEM_H * grow);
        let squash = (eased * std::f32::consts::TAU).cos().abs().max(0.03);
        let x = mid_x + jitter * (1. - eased);
        let rarity = winner.rarity.clone().unwrap_or_default();
        let rarity_tint = rarity_color(&rarity);
        let mut card = reel_card(
            winner.card_url.as_deref(),
            w * squash,
            h,
            Rgba {
                a: 0.8,
                ..rarity_tint
            }
            .into(),
            cx,
        )
        .relative();
        // Two passes of light once it has settled.
        let lit = shown - 940.;
        if lit > 0. && lit < 850. * 2. + 900. {
            let phase = lit % (850. + 900.);
            if phase < 850. {
                let p = phase / 850.;
                card = card.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(gpui::relative(-0.5 + 1.8 * p))
                        .w(gpui::relative(0.4))
                        .flex()
                        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(theme::alpha(0xffffff, 0.), 0.),
                            gpui::linear_color_stop(theme::alpha(0xffffff, 0.28), 1.),
                        )))
                        .child(div().flex_1().h_full().bg(gpui::linear_gradient(
                            90.,
                            gpui::linear_color_stop(theme::alpha(0xffffff, 0.28), 0.),
                            gpui::linear_color_stop(theme::alpha(0xffffff, 0.), 1.),
                        ))),
                );
            }
        }
        layer = layer.child(
            div()
                .absolute()
                .left(px(x - w * squash / 2.))
                .top(px(mid_y - h / 2.))
                .opacity(alpha * appear)
                .child(card),
        );
        // The rarity under it once it faces front.
        if turn >= 1. && !rarity.is_empty() {
            let label_alpha = alpha * ((shown - 940.) / 250.).clamp(0., 1.);
            layer = layer.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(mid_y + h / 2. + 18.))
                    .flex()
                    .justify_center()
                    .opacity(label_alpha)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rarity_tint)
                            .child(tf("rewards_card_rarity", &[&rarity_name(&rarity)])),
                    ),
            );
        }
    }
    layer = layer.child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(28.))
            .flex()
            .justify_center()
            .opacity(alpha * 0.8)
            .child(
                div()
                    .text_xs()
                    .text_color(theme::muted())
                    .child(t("rewards_spin_skip")),
            ),
    );
    Some(gpui::deferred(layer).with_priority(50).into_any_element())
}

static REWARDS: LazyLock<RwLock<Rewards>> = LazyLock::new(Default::default);

/// Fetches the challenges when older than five minutes, for another account, or on `force`.
pub fn refresh(force: bool, cx: &mut App) {
    if !session::signed_in() {
        return;
    }
    let epoch = session::epoch();
    {
        let mut r = REWARDS.write().unwrap();
        if r.epoch != Some(epoch) {
            *r = Rewards::default();
        } else if r.loading || (!force && r.fetched_at.is_some_and(|t| t.elapsed() < REFRESH)) {
            return;
        }
        r.epoch = Some(epoch);
        r.loading = true;
    }
    let fetch = rt::spawn(async move { rt::api().challenges().await });
    cx.spawn(async move |cx| {
        let result = fetch.await;
        {
            let mut r = REWARDS.write().unwrap();
            if r.epoch != Some(epoch) {
                return;
            }
            r.loading = false;
            r.fetched_at = Some(Instant::now());
            match result {
                Some(Ok(list)) => {
                    r.challenges = list;
                    r.error = None;
                }
                Some(Err(e)) => r.error = Some(e.to_string()),
                None => {}
            }
        }
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// What the rewards hub shows of the challenges.
pub(crate) struct Snapshot {
    pub challenges: Vec<DailyChallenge>,
    pub claiming: Option<String>,
    /// Nothing has arrived yet.
    pub waiting: bool,
    pub error: Option<String>,
    pub claim_error: Option<String>,
}

pub(crate) fn snapshot(cx: &mut App) -> Snapshot {
    refresh(false, cx);
    let r = REWARDS.read().unwrap();
    Snapshot {
        challenges: r.challenges.clone(),
        claiming: r.claiming.clone(),
        waiting: r.loading || (r.error.is_none() && r.fetched_at.is_none()),
        error: r.error.clone(),
        claim_error: r.claim_error.clone(),
    }
}

/// Today's reward: the `daily` challenge, else the first.
fn daily(list: &[DailyChallenge]) -> Option<&DailyChallenge> {
    list.iter()
        .find(|c| c.recurrence.as_deref() == Some("daily"))
        .or_else(|| list.first())
}

/// A reward (the daily one or another case) can be claimed now.
pub fn claimable() -> bool {
    let r = REWARDS.read().unwrap();
    r.epoch == Some(session::epoch())
        && r.challenges
            .iter()
            .any(|c| c.is_unlocked() && !c.is_claimed())
}

/// `KCIKTV_DEMO_CLAIM=1`: "Claim" plays the roulette on a fake result without spending the day's reward.
fn demo_claim() -> bool {
    std::env::var_os("KCIKTV_DEMO_CLAIM").is_some_and(|v| v == "1")
}

/// A fake claim answer for [`demo_claim`]: a reel of real collectible cards, one of them won.
async fn demo_roulette() -> kciktv_core::Result<kciktv_core::api_gamification::ClaimedChallenge> {
    let cards: Vec<_> = rt::api()
        .collectibles()
        .await?
        .into_iter()
        .filter(|c| c.card_url.as_deref().is_some_and(|u| !u.is_empty()))
        .take(14)
        .collect();
    let pick = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0)
        % cards.len().max(1);
    let winner = cards.get(pick).map(|c| ChallengeWinner {
        card_url: c.card_url.clone(),
        id: Some(c.id.clone()),
        rarity: c.rarity.clone(),
    });
    let roulette = cards
        .iter()
        .map(|c| RouletteItem {
            id: c.id.clone(),
            item_url: c.card_url.clone(),
        })
        .collect();
    Ok(kciktv_core::api_gamification::ClaimedChallenge {
        winner,
        roulette,
        ..Default::default()
    })
}

fn claim(id: String, cx: &mut App) {
    let epoch = session::epoch();
    {
        let mut r = REWARDS.write().unwrap();
        if r.claiming.is_some() {
            return;
        }
        r.claiming = Some(id.clone());
        r.claim_error = None;
    }
    cx.refresh_windows();
    let work = rt::spawn({
        let id = id.clone();
        async move {
            if demo_claim() {
                demo_roulette().await
            } else {
                rt::api().claim_challenge(&id).await
            }
        }
    });
    cx.spawn(async move |cx| {
        let result = work.await;
        {
            let mut r = REWARDS.write().unwrap();
            r.claiming = None;
            if r.epoch != Some(epoch) {
                return;
            }
            match result {
                Some(Ok(claimed)) => {
                    if let Some(w) = &claimed.winner {
                        r.spin = Spin::new(id.clone(), &claimed.roulette, w);
                    }
                    if let Some(c) = r.challenges.iter_mut().find(|c| c.id == id) {
                        c.winner = claimed.winner.or(Some(ChallengeWinner::default()));
                        if claimed.consolation.is_some() {
                            c.consolation = claimed.consolation;
                        }
                    }
                }
                Some(Err(e)) => {
                    log::warn!("claiming the daily reward failed: {e}");
                    r.claim_error = Some(tf("claim_failed", &[&e]).to_string());
                }
                None => {}
            }
        }
        let _ = cx.update(|cx| {
            // Start loading the reel's pictures now, so it spins with them.
            let urls: Vec<String> = REWARDS
                .read()
                .unwrap()
                .spin
                .as_ref()
                .map(|s| {
                    s.reel
                        .iter()
                        .flatten()
                        .cloned()
                        .chain(s.winner.card_url.clone())
                        .collect()
                })
                .unwrap_or_default();
            for url in urls {
                crate::ui::images::get(&url, cx);
            }
            crate::account::account_menu::invalidate_level();
            crate::account::streak::invalidate();
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The card won, beside its rarity.
fn winner_view(w: &ChallengeWinner, cx: &mut App) -> AnyElement {
    let rarity = w.rarity.clone().unwrap_or_default();
    let tint = rarity_color(&rarity);
    let url = w
        .card_url
        .as_deref()
        .map(|u| kciktv_core::format::cdn_sized(u, 256, 80));
    let mut card = div()
        .flex_none()
        .w(px(96.))
        .h(px(134.))
        .rounded(px(theme::R_MD))
        .overflow_hidden()
        .bg(theme::alpha(0x000000, 0.25))
        .border_2()
        .border_color(Rgba { a: 0.7, ..tint });
    match url.as_deref().and_then(|u| crate::ui::images::get(u, cx)) {
        Some(image) => card = card.child(img(image).size_full().object_fit(ObjectFit::Fill)),
        None if url.is_some() => {
            card = card.child(ui::skeleton(
                "winner-card-sk",
                gpui::relative(1.),
                gpui::relative(1.),
                0.,
            ))
        }
        None => {
            card = card
                .flex()
                .items_center()
                .justify_center()
                .child(ui::icon("gem", 28.).text_color(tint))
        }
    }
    div()
        .flex()
        .items_center()
        .gap(px(theme::S4))
        .child(card)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::S2))
                .min_w_0()
                .child(widgets::accent_pill(
                    Some("circle-check"),
                    t("rewards_claimed_today"),
                ))
                .when(!rarity.is_empty(), |d| {
                    d.child(
                        div()
                            .text_base()
                            .text_color(tint)
                            .font_weight(FontWeight::BOLD)
                            .child(tf("rewards_card_rarity", &[&rarity_name(&rarity)])),
                    )
                }),
        )
        .into_any_element()
}

/// Minutes watched of minutes needed, and when the day resets.
fn progress_footer(c: &DailyChallenge, done: i64, need: i64) -> Div {
    let reset = secs_until(c.window.as_ref().and_then(|w| w.ends_at.as_deref())).filter(|s| *s > 0);
    div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .text_xs()
        .text_color(theme::dim())
        .child(div().flex_1().child(tf(
            "rewards_watched_of",
            &[&fmt_minutes(done.min(need)), &fmt_minutes(need)],
        )))
        .when_some(reset, |d, left| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(ui::icon("clock", 12.).text_color(theme::dim()))
                    .child(tf("rewards_resets_in", &[&fmt_span(left)])),
            )
        })
}

pub(crate) fn challenge_view(c: &DailyChallenge, claiming: bool, cx: &mut App) -> Div {
    let mut parts = challenge_body(c, claiming, cx);
    if let Some(odds) = odds_view(c) {
        parts.push(div().h(px(1.)).bg(theme::edge()).into_any_element());
        parts.push(odds);
    }
    tile(theme::R_MD)
        .p(px(theme::S3))
        .child(widgets::stack(theme::S3, parts))
}

/// A case card for the rewards page: name and reset, claim (or card won), odds. It fills its cell's height so a
/// row's cards line up.
pub(crate) fn case_card(c: &DailyChallenge, claiming: bool, cx: &mut App) -> Div {
    let weekly = c.recurrence.as_deref() == Some("weekly");
    let reset = secs_until(c.window.as_ref().and_then(|w| w.ends_at.as_deref()))
        .filter(|s| *s > 0 && c.is_claimed());
    let name: SharedString = if c.name.is_empty() {
        t("rewards_daily")
    } else {
        c.name.clone().into()
    };
    let head = div()
        .flex()
        .items_center()
        .gap(px(theme::S2))
        .child(
            ui::icon(if weekly { "calendar-clock" } else { "gift" }, 16.)
                .text_color(theme::muted()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .child(name),
        )
        .when(c.featured, |d| {
            d.child(widgets::accent_pill(Some("sparkles"), t("hub_featured")))
        })
        .when_some(reset, |d, left| {
            d.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .text_xs()
                    .text_color(theme::dim())
                    .child(ui::icon("clock", 12.).text_color(theme::dim()))
                    .child(tf("rewards_resets_in", &[&fmt_span(left)])),
            )
        });
    tile(theme::R_CARD)
        .flex()
        .flex_col()
        .flex_1()
        .overflow_hidden()
        .child(
            div()
                .px(px(theme::S4))
                .pt(px(theme::S4))
                .pb(px(theme::S3))
                .child(head),
        )
        .child(
            div()
                .px(px(theme::S4))
                .pb(px(theme::S4))
                .child(widgets::stack(theme::S3, challenge_body(c, claiming, cx))),
        )
        .child(div().flex_1())
        .children(odds_view(c).map(|odds| {
            div()
                .px(px(theme::S4))
                .py(px(theme::S3))
                .border_t_1()
                .border_color(theme::edge())
                .bg(theme::ink(0.02))
                .child(odds)
        }))
}

/// Each rarity's odds: a split bar, then a two-column legend.
fn odds_view(c: &DailyChallenge) -> Option<AnyElement> {
    if c.drop_table.is_empty() {
        return None;
    }
    let total: i64 = c.drop_table.iter().map(|e| e.weighting).sum();
    let mut bar = div()
        .flex()
        .w_full()
        .h(px(6.))
        .gap(px(2.))
        .rounded_full()
        .overflow_hidden();
    for e in &c.drop_table {
        let share = e.percent_of(total) as f32 / 100.;
        if share > 0. {
            bar = bar.child(
                div()
                    .h_full()
                    .flex_grow()
                    .flex_basis(gpui::relative(share))
                    .bg(rarity_color(&e.rarity)),
            );
        }
    }
    let entry = |e: &kciktv_core::api_gamification::DropTableEntry| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .child(
                div()
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(rarity_color(&e.rarity)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme::muted())
                    .child(rarity_name(&e.rarity)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(theme::dim())
                    .child(format!("{:.1}%", e.percent_of(total))),
            )
    };
    let mut legend = div().flex().flex_col().w_full().gap(px(4.));
    for pair in c.drop_table.chunks(2) {
        legend = legend.child(
            div()
                .flex()
                .w_full()
                .gap(px(theme::S4))
                .child(entry(&pair[0]))
                .child(match pair.get(1) {
                    Some(e) => entry(e),
                    None => div().flex_1(),
                }),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(theme::S2))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::muted())
                    .child(t("daily_reward_rarity_title")),
            )
            .child(bar)
            .child(legend)
            .into_any_element(),
    )
}

/// A case's claim, progress, card won and bonus (everything but the odds).
fn challenge_body(c: &DailyChallenge, claiming: bool, cx: &mut App) -> Vec<AnyElement> {
    let (done, need) = c.minutes();
    let mut parts: Vec<AnyElement> = Vec::new();
    if c.winner.is_some() && spinning(&c.id) {
        parts.push(
            widgets::busy_button(
                SharedString::from(format!("claim-{}", c.id)),
                t("daily_reward_claiming_button"),
            )
            .w_full()
            .into_any_element(),
        );
    } else if let Some(w) = &c.winner {
        parts.push(winner_view(w, cx));
        if demo_claim() {
            // Demo only: replay the roulette on a fake result (claims nothing).
            let id = c.id.clone();
            parts.push(
                widgets::primary_button_icon(
                    SharedString::from(format!("demo-{}", c.id)),
                    None,
                    "Demo",
                )
                .w_full()
                .on_click(move |_, _, cx| claim(id.clone(), cx))
                .into_any_element(),
            );
        }
    } else if c.is_unlocked() {
        let id = c.id.clone();
        let claim_id = SharedString::from(format!("claim-{}", c.id));
        parts.push(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("rewards_ready"))
                .into_any_element(),
        );
        parts.push(if claiming {
            widgets::busy_button(claim_id, t("daily_reward_claiming_button"))
                .w_full()
                .into_any_element()
        } else {
            widgets::primary_button_icon(
                claim_id,
                None,
                if demo_claim() {
                    SharedString::from(format!("{} (demo)", t("daily_reward_claim_button")))
                } else {
                    t("daily_reward_claim_button")
                },
            )
            .w_full()
            .on_click(move |_, _, cx| claim(id.clone(), cx))
            .into_any_element()
        });
    } else {
        parts.push(
            div()
                .text_sm()
                .text_color(theme::muted())
                .child(tf("rewards_locked", &[&fmt_minutes(need - done)]))
                .into_any_element(),
        );
        parts.push(accent_bar(done as f32 / need.max(1) as f32, 6.).into_any_element());
    }
    if c.winner.is_none() {
        parts.push(progress_footer(c, done, need).into_any_element());
    }
    if let Some(bonus) = c.consolation.as_ref().filter(|b| b.watch_time_minutes > 0) {
        parts.push(
            widgets::icon_text(
                "sparkle",
                12.,
                theme::warning(),
                tf("rewards_bonus", &[&fmt_minutes(bonus.watch_time_minutes)]),
            )
            .text_xs()
            .text_color(theme::muted())
            .into_any_element(),
        );
    }
    parts
}

fn skeleton_body() -> Div {
    tile(theme::R_CARD + 2.)
        .flex()
        .flex_col()
        .gap(px(theme::S3))
        .p(px(theme::S3 + 2.))
        .child(ui::skeleton_lines("rewards-sk", 2, 11.))
        .child(ui::skeleton(
            "rewards-sk-bar",
            gpui::relative(1.),
            px(6.),
            3.,
        ))
        .child(div().flex().gap(px(6.)).children((0..4).map(|i| {
            ui::skeleton(
                gpui::ElementId::NamedInteger("rewards-sk-chip".into(), i),
                px(64.),
                px(22.),
                11.,
            )
        })))
}

fn content(
    root: &WeakEntity<Root>,
    dismiss: impl Fn(&mut gpui::Window, &mut App) + Clone + 'static,
    cx: &mut App,
) -> AnyElement {
    refresh(false, cx);
    let r = REWARDS.read().unwrap();
    let challenges = r.challenges.clone();
    let claiming = r.claiming.clone();
    let (waiting, error, claim_error) = (
        r.loading || (r.error.is_none() && r.fetched_at.is_none()),
        r.error.clone(),
        r.claim_error.clone(),
    );
    drop(r);
    let mut body: Vec<AnyElement> = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child(t("rewards_daily")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::muted())
                    .child(t("rewards_description")),
            )
            .into_any_element(),
    ];
    match daily(&challenges) {
        Some(today) => {
            body.push(
                challenge_view(today, claiming.as_deref() == Some(today.id.as_str()), cx)
                    .into_any_element(),
            );
            for other in challenges.iter().filter(|c| c.id != today.id) {
                let (done, need) = other.minutes();
                // A case ready to open (or opening) gets the full claim, the roulette included.
                if (other.is_unlocked() && !other.is_claimed()) || spinning(&other.id) {
                    let name: SharedString = if other.name.is_empty() {
                        capitalize(other.recurrence.as_deref().unwrap_or("challenge")).into()
                    } else {
                        other.name.clone().into()
                    };
                    body.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(challenge_view(
                                other,
                                claiming.as_deref() == Some(other.id.as_str()),
                                cx,
                            ))
                            .into_any_element(),
                    );
                    continue;
                }
                body.push(
                    tile(theme::R_MD)
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .px(px(theme::S3))
                        .py(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(theme::S2))
                                .text_sm()
                                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(
                                    capitalize(other.recurrence.as_deref().unwrap_or("challenge")),
                                ))
                                .child(if other.is_claimed() {
                                    widgets::accent_pill(
                                        Some("check"),
                                        t("daily_reward_claimed_button"),
                                    )
                                } else {
                                    div().text_xs().text_color(theme::dim()).child(format!(
                                        "{} / {}",
                                        fmt_minutes(done),
                                        fmt_minutes(need)
                                    ))
                                }),
                        )
                        .when(!other.is_claimed(), |d| {
                            d.child(accent_bar(done as f32 / need.max(1) as f32, 4.))
                        })
                        .into_any_element(),
                );
            }
        }
        None if waiting => body.push(skeleton_body().into_any_element()),
        None => body.push(match &error {
            Some(e) => widgets::notice(
                "triangle-alert",
                theme::warning(),
                format!("{}: {e}", t("daily_reward_load_error")),
            )
            .into_any_element(),
            None => widgets::state(
                "calendar",
                theme::muted(),
                t("rewards_none_today"),
                None,
                None,
            )
            .py(px(theme::S6))
            .into_any_element(),
        }),
    }
    if let Some(e) = claim_error {
        body.push(widgets::error_note(e).into_any_element());
    }
    let root = root.clone();
    body.push(
        widgets::ghost_button("rewards-hub", None, t("hub_title"))
            .on_click(move |_, window, cx| {
                dismiss(window, cx);
                go(&root, Route::Rewards, cx);
            })
            .into_any_element(),
    );
    widgets::pop_in(
        "rewards-anim",
        theme::menu_pane()
            .relative()
            .p(px(theme::S4))
            .w(px(340.))
            .child(widgets::stack(theme::S3, body)),
    )
}

/// How often the ready reward button stirs, and for how long.
const PULSE: Duration = Duration::from_secs(10);
const BURST: Duration = Duration::from_millis(1000);
static PULSE_EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static PULSE_TICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Redraws the top bar at each burst while a reward waits (one timer, gone once claimed).
fn ensure_pulse(root: WeakEntity<Root>, cx: &mut App) {
    use std::sync::atomic::Ordering;
    if PULSE_TICKING.swap(true, Ordering::SeqCst) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            let into = PULSE_EPOCH.elapsed().as_millis() % PULSE.as_millis();
            let wait = PULSE.as_millis() - into;
            cx.background_executor()
                .timer(Duration::from_millis(wait as u64 + 5))
                .await;
            if !claimable() || root.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
        PULSE_TICKING.store(false, Ordering::SeqCst);
    })
    .detach();
}

fn ease_out(p: f32) -> f32 {
    1. - (1. - p).powi(3)
}

/// The gift button in the top bar (nothing when signed out).
pub fn button(root: WeakEntity<Root>, cx: &mut App) -> AnyElement {
    if !session::signed_in() {
        return div().into_any_element();
    }
    refresh(false, cx);
    let ready = claimable();
    // Icon only (Kick's cup); with a reward waiting it lights up, rings pulse out and the cup shakes now and then.
    let face = if ready {
        ensure_pulse(root.clone(), cx);
        // One short burst every PULSE, not a looping animation (that would redraw the window every frame).
        let burst = PULSE_EPOCH.elapsed().as_secs() / PULSE.as_secs();
        let lit = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .with_animation(
                ("rewards-burst", burst as usize),
                Animation::new(BURST),
                |d, t| {
                    let ring = |delay: f32| {
                        let p = ((t - delay) / 0.55).clamp(0., 1.);
                        let grow = px(-7. * ease_out(p));
                        div()
                            .absolute()
                            .top(grow)
                            .left(grow)
                            .right(grow)
                            .bottom(grow)
                            .rounded_full()
                            .border_1()
                            .border_color(theme::accent())
                            .opacity(if p > 0. && p < 1. { 0.7 * (1. - p) } else { 0. })
                    };
                    // A damped wobble over the first 60 %.
                    let p = (t / 0.6).min(1.);
                    let angle = (p * std::f32::consts::PI * 6.).sin() * (1. - p) * 0.32;
                    d.child(ring(0.)).child(ring(0.25)).child(
                        ui::icon("trophy-star", 17.)
                            .text_color(theme::accent())
                            .with_transformation(Transformation::rotate(radians(angle))),
                    )
                },
            );
        div().relative().size(px(30.)).child(lit).child(
            div()
                .absolute()
                .top(px(3.))
                .right(px(3.))
                .size(px(8.))
                .rounded_full()
                .bg(theme::danger())
                .border_2()
                .border_color(theme::bg()),
        )
    } else {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(30.))
            .child(ui::icon("trophy-star", 18.).text_color(theme::muted()))
    };
    let tip = if ready {
        t("rewards_claim_now")
    } else {
        t("rewards_daily")
    };
    let trigger = Button::new("rewards-button")
        .ghost()
        .rounded_full()
        .tooltip(tip)
        .child(face);
    Popover::new("rewards-popover")
        .appearance(false)
        .anchor(Corner::TopRight)
        .trigger(trigger)
        .content(move |_, _window, cx| {
            let popover = cx.entity();
            let dismiss = move |window: &mut gpui::Window, cx: &mut App| {
                popover.update(cx, |p, cx| p.dismiss(window, cx))
            };
            content(&root, dismiss, cx)
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        crate::system::i18n::set_language("en");
        assert_eq!(fmt_minutes(95), "1h 35m");
        assert_eq!(fmt_minutes(40), "40m");
        assert_eq!(fmt_minutes(120), "2h");
        assert_eq!(fmt_span(86_400 * 2), "2d");
        assert_eq!(fmt_span(90_000), "1d 1h");
        assert_eq!(fmt_span(3_700), "1h 1m");
        assert_eq!(fmt_span(10), "1m");
        assert_eq!(rarity_name("RARE"), "Rare");
        assert!(secs_until(Some("2000-01-01T00:00:00Z")).unwrap() < 0);
        assert!(secs_until(Some("2999-01-01T00:00:00.123Z")).unwrap() > 0);
        assert_eq!(day_of(Some("2026-10-06T11:00:00Z")), "2026-10-06");
        assert_eq!(capitalize("rare"), "Rare");
    }
}
