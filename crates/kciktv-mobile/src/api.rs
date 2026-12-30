//! The core's [`KickApi`] for Kotlin through one entry point, [`call`]: a method name and a JSON object of
//! arguments in, JSON out (the core's models with Kick's field names, as the app's Gson models read them).
//! A new method is a line in [`dispatch`], with no new binding.

use kciktv_core::api_clips::ClipSource;
use kciktv_core::{Error, KickApi};
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

/// The process's API on the shared client (its proxy, its 401 reporting).
static API: LazyLock<KickApi> = LazyLock::new(|| KickApi::with_static(crate::client()));

pub fn api() -> &'static KickApi {
    &API
}

/// The signed-in session's token (with or without `Bearer `), none when signed out.
#[uniffi::export]
pub fn set_api_token(token: Option<String>) {
    API.set_token(token.filter(|t| !t.trim().is_empty()));
}

/// Runs the core's `method` with `args` (a JSON object) and answers its result as JSON.
#[uniffi::export(async_runtime = "tokio")]
pub async fn call(method: String, args: String) -> Result<String, Error> {
    let args: Value = if args.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(&args).map_err(|e| Error::Other(format!("{method}: bad arguments: {e}")))?
    };
    dispatch(&method, &Args(&method, &args)).await
}

/// A call's arguments, read by name.
struct Args<'a>(&'a str, &'a Value);

impl Args<'_> {
    fn opt_str(&self, key: &str) -> Option<String> {
        match self.1.get(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }

    fn str(&self, key: &str) -> Result<String, Error> {
        self.opt_str(key).ok_or_else(|| self.missing(key))
    }

    fn str_or(&self, key: &str, default: &str) -> String {
        self.opt_str(key).filter(|s| !s.is_empty()).unwrap_or_else(|| default.to_string())
    }

    fn opt_i64(&self, key: &str) -> Option<i64> {
        match self.1.get(key)? {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    fn i64(&self, key: &str) -> Result<i64, Error> {
        self.opt_i64(key).ok_or_else(|| self.missing(key))
    }

    fn f64(&self, key: &str) -> Result<f64, Error> {
        match self.1.get(key) {
            Some(Value::Number(n)) => n.as_f64().ok_or_else(|| self.missing(key)),
            Some(Value::String(s)) => s.trim().parse().map_err(|_| self.missing(key)),
            _ => Err(self.missing(key)),
        }
    }

    fn bool_or(&self, key: &str, default: bool) -> bool {
        self.1.get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    fn strs(&self, key: &str) -> Vec<String> {
        self.1
            .get(key)
            .and_then(Value::as_array)
            .map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    fn missing(&self, key: &str) -> Error {
        Error::Other(format!("{}: missing argument `{key}`", self.0))
    }
}

fn json<T: Serialize>(value: T) -> Result<String, Error> {
    serde_json::to_string(&value).map_err(|e| Error::Other(format!("encoding the answer: {e}")))
}

/// A draft as Android reads it: the video to trim in `url` and whole seconds (Gson's `Int` refuses fractions).
fn draft_for_app(draft: &kciktv_core::api_clips::ClipDraft) -> serde_json::Value {
    let seconds = draft.duration().round() as i64;
    let sources: Vec<_> = draft
        .clip_editor
        .iter()
        .flat_map(|e| e.video_sources.iter())
        .filter_map(|s| Some(serde_json::json!({ "format": s.format.clone().unwrap_or_default(), "source": s.source.clone()? })))
        .collect();
    serde_json::json!({
        "id": draft.id,
        "url": draft.video_url(),
        "thumbnails": draft.thumbnails,
        "source_duration": seconds,
        "clip_editor": { "video_sources": sources, "duration": seconds },
    })
}

/// A channel as Android's `ChannelItem` reads it (its camelCase names).
fn channel_for_app(c: &kciktv_core::models::item::ChannelItem) -> serde_json::Value {
    serde_json::json!({
        "id": c.id,
        "slug": c.slug,
        "username": c.username,
        "title": c.title,
        "viewerCount": c.viewer_count.clamp(0, i32::MAX as i64),
        "thumbnailUrl": c.thumbnail_url,
        "profilePicUrl": c.profile_pic_url,
        "playbackUrl": c.playback_url,
        "categoryName": c.category_name,
        "categorySlug": c.category_slug,
        "language": c.language,
        "isLive": c.is_live,
        "isMature": c.is_mature,
        "verified": c.verified,
        "offlineBannerUrl": c.offline_banner_url,
        "startTimeMillis": c.start_time_ms,
        "tags": c.tags,
        "livestreamId": c.livestream_id,
        "categoryId": c.category_id,
        "livestreamSlug": c.livestream_slug,
        "chatroomId": c.chatroom_id,
    })
}

/// A search hit with its kind in `type` and Android's `SearchResultItem` names.
fn search_hit_for_app(hit: &kciktv_core::models::search::SearchResultItem) -> serde_json::Value {
    use kciktv_core::models::search::SearchResultItem as Hit;
    match hit {
        Hit::Channel { id, slug, username, is_live, verified, followers_count, profile_pic } => serde_json::json!({
            "type": "channel", "id": id, "slug": slug, "username": username, "isLive": is_live,
            "verified": verified, "followersCount": (*followers_count).clamp(0, i32::MAX as i64), "profilePic": profile_pic,
        }),
        Hit::Category { id, slug, name, image_url, parent } => serde_json::json!({
            "type": "category", "id": id, "slug": slug, "name": name, "imageUrl": image_url, "parent": parent,
        }),
        Hit::Tag { id, label } => serde_json::json!({ "type": "tag", "id": id, "label": label }),
    }
}

/// A clip's source as the app names it: `{"kind":"live","video_id":…}` or `{"kind":"video","uuid":…,"start":…}`.
fn clip_source(a: &Args<'_>) -> Result<ClipSource, Error> {
    match a.str("kind")?.as_str() {
        "live" => Ok(ClipSource::Live { video_id: a.str("video_id")? }),
        "video" => Ok(ClipSource::Video { uuid: a.str("uuid")?, start: a.opt_i64("start").unwrap_or(0) }),
        other => Err(Error::Other(format!("unknown clip source `{other}`"))),
    }
}

async fn dispatch(method: &str, a: &Args<'_>) -> Result<String, Error> {
    let api = api();
    match method {
        // `{clips, nextCursor}` (web.kick.com's lists; empty pages skipped).
        "browse_clips" => json(api.browse_clips(&a.str_or("sort", "view"), &a.str_or("time", "day"), a.opt_str("cursor")).await?),
        "category_clips" => json(
            api.category_clips(&a.str("slug")?, &a.str_or("sort", "view"), &a.str_or("time", "day"), a.opt_str("cursor"))
                .await?,
        ),
        "channel_clips" => json(
            api.channel_clips_filled(&a.str("slug")?, a.opt_str("cursor"), &a.str_or("sort", "date"), &a.str_or("time", "all"))
                .await?,
        ),
        // One clip with its address to play (web.kick.com, else api/v2's play details).
        "clip_play" => json(api.clip_play(&a.str("clip_id")?).await?),
        // `"https://…mp4"` (signed in).
        "clip_download_url" => json(api.clip_download_url(&a.str("clip_id")?).await?),
        // A draft to trim (signed in), in Android's `ClipResponse` shape: `{id, url, thumbnails, source_duration, clip_editor}`.
        "create_clip_draft" => json(draft_for_app(&api.create_clip_draft(&clip_source(a)?).await?)),
        "finalize_clip" => json(
            api.finalize_clip(&clip_source(a)?, &a.str("clip_id")?, a.f64("start")?, a.f64("duration")?, &a.str_or("title", ""))
                .await?,
        ),
        // The live broadcast's video id, the one a live clip is made from (`null` when Kick has none yet).
        "live_video_id" => json(api.live_video_id(&a.str("slug")?).await?),
        // Cross-ban: the channels the user moderates, then one ban per call so the app can show progress.
        "crossban_channels" => json(api.moderated_list(&a.str_or("own", "")).await?),
        // `note`: the moderator's own words first; `credit` false: no "Automated by KCIKTV".
        "crossban_reason" => json(kciktv_core::crossban::reason_with(
            &a.opt_str("note").unwrap_or_default(),
            &a.str("origin")?,
            &a.str("by")?,
            a.bool_or("credit", true),
        )),
        "crossban_ban" => json(api.cross_ban_one(&a.str("slug")?, &a.str("username")?, &a.str("reason")?).await),
        // What the cross-ban did, said in the origin channel's chat.
        "crossban_notice" => json(api.cross_ban_notice(&a.str("slug")?, &a.str("text")?).await?),
        // A page of the channel's pending unban requests (`cursor`, `username`: the search), and approving or
        // rejecting one.
        "unban_requests" => json(
            api.unban_requests(a.i64("channel_id")?, a.opt_str("cursor").as_deref(), a.opt_str("username").as_deref())
                .await?,
        ),
        "unban_resolve" => json(
            api.resolve_unban_request(a.i64("channel_id")?, &a.str("id")?, a.bool_or("approve", false)).await?,
        ),

        // The followed channels (signed in): v1's live ones with thumbnails merged with v2's page, as Android's
        // `ChannelListData` (`after`: v2's cursor).
        "following" => {
            let data = api.following(a.opt_str("after").as_deref()).await?;
            json(serde_json::json!({
                "channels": data.channels.iter().map(channel_for_app).collect::<Vec<_>>(),
                "nextCursor": data.next_cursor,
            }))
        }
        // Channels, categories and tags matching `query`: `[{type:"channel"|"category"|"tag", …}]`.
        "search" => json(api.search_items(&a.str("query")?).await?.iter().map(search_hit_for_app).collect::<Vec<_>>()),

        // Blerp: `cookies` is the Blerp session's cookie header, never logged.
        // The channel's soundboard, the viewer's account and balances; `null` when the channel has none.
        "blerp_channel" => json(api.blerp_channel(&a.str("slug")?, a.opt_str("cookies").as_deref()).await?.map(|c| crate::blerp::channel(&c))),
        // One page of the featured soundboard (`page` from 1; `tab`: a TAB_* key or a chip's): `{sounds, hasNextPage}`.
        "blerp_sounds" => {
            let query = kciktv_core::api_blerp::SoundQuery {
                streamer_id: a.str("streamer_id")?,
                profile_id: a.opt_str("profile_id"),
                page: a.opt_i64("page").unwrap_or(1).max(1) as u32,
                per_page: a.opt_i64("per_page").unwrap_or(12).clamp(1, 60) as u32,
                search: a.opt_str("search").filter(|s| !s.trim().is_empty()),
                tab: a.opt_str("tab").unwrap_or_default(),
                visible_chips: a.strs("visible_chips"),
                saved: false,
            };
            let page = api.blerp_sounds(&query, a.opt_str("cookies").as_deref()).await?;
            let board = crate::blerp::board(a.opt_str("url_key"), a.opt_str("streamer_name"));
            json(crate::blerp::page(&page, board.as_ref()))
        }
        // One page of a curated section under the grid (`kind`: sounds, tts, video; `page` from the answer's
        // `currentPage` + 1, first 0 for sounds and 1 for the others; `seed` kept for its pages).
        "blerp_curated" => {
            let kind = crate::blerp::curated_kind(&a.str_or("kind", "sounds"));
            let query = kciktv_core::api_blerp::CuratedQuery {
                kind,
                streamer_id: a.str("streamer_id")?,
                profile_id: a.opt_str("profile_id"),
                page: a.opt_i64("page").map(|p| p.max(0) as u32).unwrap_or_else(|| kind.first_page()),
                per_page: 0,
                search: a.opt_str("search").filter(|s| !s.trim().is_empty()),
                seed: a.opt_i64("seed").unwrap_or(0).clamp(0, u32::MAX as i64) as u32,
            };
            let page = api.blerp_curated(&query, a.opt_str("cookies").as_deref()).await?;
            let board = crate::blerp::board(a.opt_str("url_key"), a.opt_str("streamer_name"));
            json(crate::blerp::page(&page, board.as_ref()))
        }
        // One page of the viewer's library (signed in; `page` from 0; `filter`: all, favorites, creations,
        // collections, videos, voices): `{sounds, collections, hasNextPage}`.
        "blerp_library" => {
            let query = kciktv_core::api_blerp::LibraryQuery {
                filter: crate::blerp::library_filter(&a.str_or("filter", "all")),
                owner_id: a.str("viewer_id")?,
                streamer_id: a.str("streamer_id")?,
                profile_id: a.opt_str("profile_id"),
                page: a.opt_i64("page").unwrap_or(0).max(0) as u32,
                per_page: 0,
                search: a.opt_str("search").filter(|s| !s.trim().is_empty()),
            };
            let got = api.blerp_library(&query, a.opt_str("cookies").as_deref()).await?;
            let board = crate::blerp::board(a.opt_str("url_key"), a.opt_str("streamer_name"));
            json(serde_json::json!({
                "sounds": got.sounds.iter().map(|s| crate::blerp::sound(s, board.as_ref())).collect::<Vec<_>>(),
                "collections": got.collections.iter().map(crate::blerp::collection).collect::<Vec<_>>(),
                "hasNextPage": got.has_next_page,
            }))
        }
        // A sound into (or out of) the viewer's favorites, nothing spent: `{saved, saveCount}`.
        "blerp_save" => {
            let r = api.blerp_save(&a.str("bite_id")?, a.bool_or("save", true), a.opt_str("cookies").as_deref()).await?;
            json(serde_json::json!({ "saved": r.saved, "saveCount": r.save_count }))
        }
        // Plays a sound paid with channel points only (never Beets or money): `{success, points, error}`.
        "blerp_play" => {
            let r = api
                .blerp_play_with_points(&a.str("streamer_id")?, &a.str("sound_id")?, a.i64("cost")?, a.opt_str("cookies").as_deref())
                .await;
            json(serde_json::json!({ "success": r.success, "points": r.points, "error": r.error }))
        }
        // One watch-time tick, as the Blerp extension sends it: `{kind: earned|tooEarly|failed, …}`.
        "blerp_earn" => json(crate::blerp::earn(api.blerp_earn(&a.str("owner_id")?, a.opt_str("cookies").as_deref()).await)),
        // The channel's bonus (points earned, never spent): `{kind: earned|tooEarly|failed, …}`.
        "blerp_claim" => json(crate::blerp::earn(api.blerp_claim(&a.str("owner_id")?, a.opt_str("cookies").as_deref()).await)),

        // The channel's past broadcasts, with their current ids.
        "channel_videos" => json(api.channel_videos_current(&a.str("slug")?).await?),
        // `"https://…m3u8"`: the video's playlist (`prefer_dvr`: the seekable one of a live broadcast).
        "video_playback_url" => json(api.video_playback_url(&a.str("video_id")?, a.bool_or("prefer_dvr", false)).await?),
        // The live stream's seekable playlist, `null` when it has none.
        "live_dvr_url" => json(api.live_dvr_url(&a.str("slug")?, a.i64("livestream_id")?).await?),
        // The broadcast `livestream_id`'s video id (`or_live`: the live one's too), `null` when not found.
        "broadcast_video_id" => {
            json(api.broadcast_video_id(&a.str("slug")?, a.i64("livestream_id")?, a.bool_or("or_live", false)).await?)
        }

        _ => Err(Error::Other(format!("unknown method `{method}`"))),
    }
}
