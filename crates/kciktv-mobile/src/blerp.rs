//! Blerp's soundboard for Android's native panel: `kciktv_core::api_blerp` types as camelCase JSON.
//! Nothing here spends Beets or money: a play is paid with the channel's points only.

use kciktv_core::api_blerp::{
    BlerpChannel, BlerpCollection, BlerpKind, BlerpSound, BlerpSoundPage, CuratedKind, EarnResult, LibraryFilter, sound_page_url,
};
use serde_json::{Value, json};

/// Blerp's sign-in page (with a Kick account), returning to the channel's soundboard after.
pub fn login_url(channel: &BlerpChannel) -> String {
    let key = channel.url_key.trim();
    if key.is_empty() {
        "https://blerp.com/login?returnTo=/soundboard-browser-extension-return".into()
    } else {
        format!("https://blerp.com/login?returnTo=/x/{key}")
    }
}

pub fn curated_name(kind: CuratedKind) -> &'static str {
    match kind {
        CuratedKind::Sounds => "sounds",
        CuratedKind::Tts => "tts",
        CuratedKind::Video => "video",
    }
}

pub fn curated_kind(name: &str) -> CuratedKind {
    match name {
        "tts" => CuratedKind::Tts,
        "video" => CuratedKind::Video,
        _ => CuratedKind::Sounds,
    }
}

pub fn library_filter(name: &str) -> LibraryFilter {
    match name {
        "favorites" => LibraryFilter::Favorites,
        "creations" => LibraryFilter::Creations,
        "collections" => LibraryFilter::Collections,
        "videos" => LibraryFilter::Videos,
        "voices" => LibraryFilter::Voices,
        _ => LibraryFilter::All,
    }
}

pub fn channel(c: &BlerpChannel) -> Value {
    json!({
        "url": c.url,
        "urlKey": c.url_key,
        "loginUrl": login_url(c),
        "ownerId": c.owner_id,
        "profileId": c.profile_id,
        "streamerName": c.streamer_name,
        "pointsDisabled": c.points_disabled,
        "points": c.points,
        "pointsName": c.points_name,
        "showManualButton": c.show_manual_button,
        "canClaim": c.can_claim(),
        "standardMs": c.standard_ms,
        "watchEarnOn": c.watch_earn_on,
        "signedInAs": c.signed_in_as,
        "avatar": c.avatar,
        "viewerId": c.viewer_id,
        "beets": c.beets,
        "beetsDisabled": c.beets_disabled,
        "wallet": c.wallet,
        "gifting": c.gifting,
        "channelCredits": c.channel_credits,
        "creditsEnabled": c.credits_enabled,
        "online": c.online,
        "paused": c.paused,
        "channelCooldownMs": c.channel_cooldown_ms,
        "userCooldownMs": c.user_cooldown_ms,
        "channelShareAtMs": c.channel_share_at_ms,
        "viewerShareAtMs": c.viewer_share_at_ms,
        "tabs": c.tabs,
        "chips": c.chips.iter().map(|chip| json!({
            "key": chip.key,
            "label": chip.label,
            "always": chip.always,
            "kinds": chip.kinds,
        })).collect::<Vec<_>>(),
        "libraryEnabled": c.library_enabled,
        "libraries": c.libraries.iter().map(|k| curated_name(*k)).collect::<Vec<_>>(),
        "bottomLibrary": c.bottom_library.map(curated_name),
    })
}

/// `pageUrl` (the extension's product link) needs the channel's soundboard key.
pub fn sound(s: &BlerpSound, board: Option<&BlerpChannel>) -> Value {
    let kind = match s.kind {
        BlerpKind::Sound => "sound",
        BlerpKind::Tts => "tts",
        BlerpKind::Video => "video",
        BlerpKind::Other => "other",
    };
    let rule = s.rule.as_ref().map(|r| {
        json!({
            "used": r.used,
            "limit": r.limit,
            "cooldownSecs": r.cooldown_secs,
            "readyAtMs": r.ready_at_ms,
            "usage": r.usage(),
            "usedUp": r.used_up(),
            "accessLabel": r.access_label(),
            "accessLine": r.access_line(),
        })
    });
    json!({
        "id": s.id,
        "kind": kind,
        "kinds": s.kinds,
        "title": s.title,
        "imageUrl": s.image_url,
        "audioUrl": s.audio_url,
        "durationMs": s.duration_ms,
        "pointsCost": s.points_cost,
        "beetsCost": s.beets_cost,
        "canPlay": s.can_play,
        "buttonId": s.button_id,
        "assetId": s.asset_id,
        "saved": s.saved,
        "saveCount": s.save_count,
        "rule": rule,
        "pageUrl": board.and_then(|b| sound_page_url(b, s)),
    })
}

pub fn page(p: &BlerpSoundPage, board: Option<&BlerpChannel>) -> Value {
    json!({
        "sounds": p.sounds.iter().map(|s| sound(s, board)).collect::<Vec<_>>(),
        "hasNextPage": p.has_next_page,
        "currentPage": p.current_page,
    })
}

pub fn collection(c: &BlerpCollection) -> Value {
    json!({ "id": c.id, "title": c.title, "imageUrl": c.image_url, "premium": c.premium, "owned": c.owned })
}

pub fn earn(r: EarnResult) -> Value {
    match r {
        EarnResult::Earned { points_incremented, total_points, interval_ms, show_manual_button } => json!({
            "kind": "earned",
            "added": points_incremented,
            "total": total_points,
            "intervalMs": interval_ms,
            "showManualButton": show_manual_button,
        }),
        EarnResult::TooEarly { retry_after_ms } => json!({ "kind": "tooEarly", "retryAfterMs": retry_after_ms }),
        EarnResult::Failed(e) => json!({ "kind": "failed", "error": e }),
    }
}

/// Just what [`sound_page_url`] reads of a channel: its soundboard key and the streamer's name.
pub fn board(url_key: Option<String>, streamer_name: Option<String>) -> Option<BlerpChannel> {
    let url_key = url_key.filter(|k| !k.trim().is_empty());
    (url_key.is_some() || streamer_name.is_some()).then(|| BlerpChannel {
        url_key: url_key.unwrap_or_default(),
        streamer_name,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_returns_to_the_soundboard() {
        let c = BlerpChannel { url_key: "jahrein".into(), ..Default::default() };
        assert_eq!(login_url(&c), "https://blerp.com/login?returnTo=/x/jahrein");
        assert!(login_url(&BlerpChannel::default()).ends_with("/soundboard-browser-extension-return"));
    }
}
