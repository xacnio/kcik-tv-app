//! Message text and display helpers for the app, the same the desktop app uses (kciktv-core `chat::events`, `format`).

/// An `[emote:ID:NAME]` tag; `start`/`end` are UTF-16 offsets (Kotlin string indexes) of the whole tag.
#[derive(Debug, Clone, uniffi::Record)]
pub struct EmoteTag {
    pub start: u32,
    pub end: u32,
    pub id: i64,
    pub name: String,
}

/// The well-formed emote tags in `content`, in order.
#[uniffi::export]
pub fn emote_tags(content: String) -> Vec<EmoteTag> {
    let tags = kciktv_core::chat::emote_tags(&content);
    if tags.is_empty() {
        return Vec::new();
    }
    // Byte offsets to UTF-16 ones, walking the text once.
    let mut out = Vec::with_capacity(tags.len());
    let (mut byte, mut unit) = (0usize, 0u32);
    let mut chars = content.char_indices().peekable();
    let mut at = |target: usize| -> u32 {
        while byte < target {
            let Some((_, c)) = chars.next() else { break };
            byte += c.len_utf8();
            unit += c.len_utf16() as u32;
        }
        unit
    };
    for tag in tags {
        let start = at(tag.start);
        let end = at(tag.end);
        out.push(EmoteTag { start, end, id: tag.id, name: tag.name.to_string() });
    }
    out
}

/// `950`, `1.2K`, `1.5M` (without the app's left-to-right mark).
#[uniffi::export]
pub fn format_viewer_count(count: i64) -> String {
    kciktv_core::format::format_viewer_count(count)
}

/// `HH:MM:SS` (hours grow past 99).
#[uniffi::export]
pub fn format_stream_time(seconds: i64) -> String {
    kciktv_core::format::format_stream_time(seconds)
}

/// `MM:SS`.
#[uniffi::export]
pub fn format_duration_short(seconds: i64) -> String {
    kciktv_core::format::format_duration_short(seconds)
}

/// From milliseconds: `HH:MM:SS` from an hour up, else `MM:SS`.
#[uniffi::export]
pub fn format_duration_ms(millis: i64) -> String {
    kciktv_core::format::format_duration_ms(millis)
}

/// `1.5 GB`, `12.0 MB`, `3.2 KB`, `512 B`.
#[uniffi::export]
pub fn format_file_size(bytes: i64) -> String {
    kciktv_core::format::format_file_size(bytes)
}

/// Milliseconds since the epoch of Kick's date formats (`…Z`, `….000000Z`, `yyyy-MM-dd HH:mm:ss`, offsets);
/// none for Kick's unset `0001-…` and anything unparseable.
#[uniffi::export]
pub fn parse_iso_millis(text: String) -> Option<i64> {
    kciktv_core::format::parse_iso_millis(&text)
}

/// `2026-12-24T21:04:57Z`.
#[uniffi::export]
pub fn to_iso_string(millis: i64) -> String {
    kciktv_core::format::to_iso_string(millis)
}

/// The CDN's inline resize parameters; URLs with a query string are left alone.
#[uniffi::export]
pub fn cdn_sized(url: String, width: u32, quality: u32) -> String {
    kciktv_core::format::cdn_sized(&url, width, quality)
}

/// Kick's default avatar for `username` (1 to 6, picked from the name the way kick.com does).
#[uniffi::export]
pub fn default_avatar_url(username: String) -> String {
    kciktv_core::format::default_avatar_url(&username)
}

/// Whether a video left `position_ms` into its `duration_ms` (0: unknown) is watched to the end.
#[uniffi::export]
pub fn vod_finished(position_ms: i64, duration_ms: i64) -> bool {
    kciktv_core::vod_progress::finished(position_ms as f64 / 1000., duration_ms as f64 / 1000.)
}

/// Whether a video left `position_ms` into its `duration_ms` resumes there and is listed under "Continue watching".
#[uniffi::export]
pub fn vod_resumable(position_ms: i64, duration_ms: i64) -> bool {
    kciktv_core::vod_progress::resumable(position_ms as f64 / 1000., duration_ms as f64 / 1000.)
}

/// How often a playing video's place is written to storage, in milliseconds (kept in memory in between).
#[uniffi::export]
pub fn vod_store_every_ms() -> i64 {
    kciktv_core::vod_progress::STORE_EVERY_SECS as i64 * 1000
}

/// How many past broadcasts the list keeps.
#[uniffi::export]
pub fn vod_keep() -> u32 {
    kciktv_core::vod_progress::KEEP as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_utf16() {
        let tags = emote_tags("ğü 😀 [emote:9:ş] x [emote:12:KEKW]".into());
        assert_eq!(tags.len(), 2);
        let text: Vec<u16> = "ğü 😀 [emote:9:ş] x [emote:12:KEKW]".encode_utf16().collect();
        let first = String::from_utf16(&text[tags[0].start as usize..tags[0].end as usize]).unwrap();
        assert_eq!(first, "[emote:9:ş]");
        let second = String::from_utf16(&text[tags[1].start as usize..tags[1].end as usize]).unwrap();
        assert_eq!(second, "[emote:12:KEKW]");
        assert_eq!((tags[1].id, tags[1].name.as_str()), (12, "KEKW"));
    }
}
