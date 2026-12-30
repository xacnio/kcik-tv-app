//! Kick's chat badges, drawn from the built-in SVGs (`assets/badges`). Subscriber badges are per channel: the
//! channel's image for the user's months when there is one, else the default star.

use gpui::{AnyElement, App, IntoElement, Pixels, SharedString, Styled, div, img};

/// The built-in asset for a badge type, if Kick's type is known.
pub fn asset(kind: &str, count: Option<i64>) -> Option<&'static str> {
    Some(match kind {
        "broadcaster" => "badges/broadcaster.svg",
        "moderator" => "badges/moderator.svg",
        "vip" => "badges/vip.svg",
        "og" => "badges/og.svg",
        "founder" => "badges/founder.svg",
        "verified" => "badges/verified.svg",
        "staff" => "badges/staff.svg",
        "sidekick" => "badges/sidekick.svg",
        "bot" => "badges/bot.svg",
        "subscriber" => "badges/subscriber-default.svg",
        "sub_gifter" => sub_gifter(count.unwrap_or(0)),
        _ => return None,
    })
}

/// Sub gifter tier by number of gifted subs (Android `BadgeRenderUtils.SUB_GIFTER_TIERS`).
fn sub_gifter(gifts: i64) -> &'static str {
    match gifts {
        500.. => "badges/sub-gifter-500.svg",
        200.. => "badges/sub-gifter-200.svg",
        100.. => "badges/sub-gifter-100.svg",
        50.. => "badges/sub-gifter-50.svg",
        25.. => "badges/sub-gifter-25.svg",
        10.. => "badges/sub-gifter-10.svg",
        5.. => "badges/sub-gifter-5.svg",
        _ => "badges/sub-gifter-1.svg",
    }
}

/// Human label for a badge type (tooltips, user cards).
pub fn label(kind: &str) -> SharedString {
    match kind {
        "broadcaster" => "Broadcaster".into(),
        "moderator" => "Moderator".into(),
        "vip" => "VIP".into(),
        "og" => "OG".into(),
        "founder" => "Founder".into(),
        "verified" => "Verified".into(),
        "staff" => "Kick Staff".into(),
        "sidekick" => "Sidekick".into(),
        "bot" => "Bot".into(),
        "subscriber" => "Subscriber".into(),
        "sub_gifter" => "Sub Gifter".into(),
        other => other.replace('_', " ").into(),
    }
}

/// One badge, `size` square; `image_url` (a channel's subscriber badge) wins over the built-in art, unknown types draw nothing.
pub fn badge(
    kind: &str,
    count: Option<i64>,
    image_url: Option<&str>,
    size: Pixels,
    cx: &mut App,
) -> Option<AnyElement> {
    badge_at(kind, count, image_url, size, None, cx).map(|(badge, _)| badge)
}

/// [`badge`] with a channel's animated badge moving at `clock` ms (`None`: still); also says whether it moves.
pub fn badge_at(
    kind: &str,
    count: Option<i64>,
    image_url: Option<&str>,
    size: Pixels,
    clock: Option<u64>,
    cx: &mut App,
) -> Option<(AnyElement, bool)> {
    badge_with(kind, count, image_url, size, clock, false, cx)
}

/// [`badge`] with the channel's image as a still, a blank its size while it loads (not the built-in art).
pub fn badge_settled(
    kind: &str,
    count: Option<i64>,
    image_url: &str,
    size: Pixels,
    cx: &mut App,
) -> Option<AnyElement> {
    badge_with(kind, count, Some(image_url), size, None, true, cx).map(|(badge, _)| badge)
}

fn badge_with(
    kind: &str,
    count: Option<i64>,
    image_url: Option<&str>,
    size: Pixels,
    clock: Option<u64>,
    blank_while_loading: bool,
    cx: &mut App,
) -> Option<(AnyElement, bool)> {
    use crate::chat::chat_view::frames;
    // Keep the line from jumping while the channel's badge loads.
    let fallback = |kind: &str| match asset(kind, count).filter(|_| !blank_while_loading) {
        Some(path) => img(path).size(size).flex_shrink_0().into_any_element(),
        None => div().size(size).flex_shrink_0().into_any_element(),
    };
    if let Some(url) = image_url.filter(|u| !u.is_empty()) {
        let Some(image) = crate::ui::images::get_small(url, f32::from(size), cx) else {
            return Some((fallback(kind), false));
        };
        // A still picture (most badges): drawn shrunk; only GIFs and WebPs may move.
        let still = !matches!(
            image.format,
            gpui::ImageFormat::Gif | gpui::ImageFormat::Webp
        );
        let Some(ms) = clock.filter(|_| !still) else {
            // Standing still: a moving one as a small still (never its full-size frames).
            let picture = if still {
                Some(image)
            } else {
                crate::ui::images::still(url, f32::from(size), cx)
            };
            return Some(match picture {
                Some(p) => (img(p).size(size).flex_shrink_0().into_any_element(), false),
                None => (fallback(kind), false),
            });
        };
        return Some(
            match frames::get(
                url,
                &image,
                crate::ui::images::small_side(f32::from(size)),
                cx,
                |cx| cx.refresh_windows(),
            ) {
                frames::Got::Ready(f) => (
                    img(f.at(ms)).size(size).flex_shrink_0().into_any_element(),
                    f.moves(),
                ),
                frames::Got::Pending => (fallback(kind), false),
                frames::Got::Failed => match crate::ui::images::still(url, f32::from(size), cx) {
                    Some(small) => (
                        img(small).size(size).flex_shrink_0().into_any_element(),
                        false,
                    ),
                    None => (fallback(kind), false),
                },
            },
        );
    }
    asset(kind, count).map(|path| {
        (
            img(path).size(size).flex_shrink_0().into_any_element(),
            false,
        )
    })
}
