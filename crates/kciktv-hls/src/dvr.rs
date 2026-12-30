//! Rewinding a live stream: Kick's DVR archive of the broadcast is an EVENT playlist (it grows while the stream
//! goes on), which can't be sought in as it is. A snapshot of it, with every address made absolute and the list
//! closed, is a finished recording the player can seek through; playing past its end means going back to live.

use url::Url;

use crate::error::HlsError;
use crate::net::parse_date_time;

/// A closed copy of a DVR media playlist.
#[derive(Clone, Debug, PartialEq)]
pub struct DvrPlaylist {
    /// The closed playlist (its addresses are absolute).
    pub text: String,
    /// Its length in seconds.
    pub duration: f64,
    /// Wall-clock time of its first segment (ms since the epoch), from `EXT-X-PROGRAM-DATE-TIME`.
    pub start_ms: Option<i64>,
    pub segments: usize,
}

impl DvrPlaylist {
    /// Wall-clock time (ms) at `position` seconds into the snapshot.
    pub fn time_at(&self, position: f64) -> Option<i64> {
        self.start_ms.map(|start| start + (position * 1000.0) as i64)
    }

    /// The position (seconds) of wall-clock time `ms`, clamped to the snapshot.
    pub fn position_of(&self, ms: i64) -> Option<f64> {
        self.start_ms.map(|start| ((ms - start) as f64 / 1000.0).clamp(0.0, self.duration))
    }
}

fn absolute(base: &Url, uri: &str) -> Result<String, HlsError> {
    base.join(uri)
        .map(|u| u.to_string())
        .map_err(|e| HlsError::new("The rewind playlist has an address that is not valid").caused_by(e))
}

/// Closes `playlist` (the media playlist read from `media_url`).
pub fn dvr_snapshot(media_url: &str, playlist: &str) -> Result<DvrPlaylist, HlsError> {
    let base = Url::parse(media_url).map_err(|e| HlsError::new("The rewind address is not valid").caused_by(e))?;
    if !playlist.trim_start().starts_with("#EXTM3U") {
        return Err(HlsError::new("The rewind playlist is not a playlist"));
    }
    if playlist.contains("#EXT-X-STREAM-INF") {
        return Err(HlsError::new("The rewind playlist is a master playlist; pick a variant first"));
    }
    let mut text = String::with_capacity(playlist.len() * 2);
    let mut duration = 0.0;
    let mut start_ms = None;
    let mut segments = 0;
    let mut ended = false;
    for raw in playlist.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-PLAYLIST-TYPE:") {
            let _ = rest;
            text.push_str("#EXT-X-PLAYLIST-TYPE:VOD\n");
            continue;
        }
        if line.starts_with("#EXT-X-ENDLIST") {
            ended = true;
        } else if let Some(length) = line.strip_prefix("#EXTINF:") {
            let length = length.split(',').next().unwrap_or("0");
            duration += length.trim().parse::<f64>().unwrap_or(0.0);
        } else if let Some(date) = line.strip_prefix("#EXT-X-PROGRAM-DATE-TIME:") {
            if start_ms.is_none() {
                // The first segment's time, less what came before it (none, normally).
                start_ms = parse_date_time(date, true).map(|d| d.timestamp_millis() - (duration * 1000.0) as i64);
            }
        } else if line.starts_with("#EXT-X-MAP:") {
            if let (Some(open), Some(close)) = (line.find("URI=\""), line.rfind('"')) {
                let uri = &line[open + 5..close];
                if close > open + 5 {
                    text.push_str(&line[..open + 5]);
                    text.push_str(&absolute(&base, uri)?);
                    text.push_str(&line[close..]);
                    text.push('\n');
                    continue;
                }
            }
        } else if !line.starts_with('#') {
            segments += 1;
            text.push_str(&absolute(&base, line)?);
            text.push('\n');
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    if segments == 0 {
        return Err(HlsError::new("The rewind playlist has no segments yet"));
    }
    if !ended {
        text.push_str("#EXT-X-ENDLIST\n");
    }
    Ok(DvrPlaylist { text, duration, start_ms, segments })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_an_event_playlist_with_absolute_addresses() {
        let playlist = "#EXTM3U\n#EXT-X-VERSION:4\n#EXT-X-PLAYLIST-TYPE:EVENT\n#EXT-X-TARGETDURATION:2\n\
            #EXT-X-PROGRAM-DATE-TIME:2026-12-25T10:00:00.000Z\n#EXT-X-BYTERANGE:1000@0\n#EXTINF:2.000,\n0.ts\n\
            #EXT-X-PROGRAM-DATE-TIME:2026-12-25T10:00:02.000Z\n#EXT-X-BYTERANGE:1200@0\n#EXTINF:2.000,\n1.ts\n";
        let dvr = dvr_snapshot("https://stream.example/a/b/720p60/byte-range-variant.m3u8?x=1", playlist).unwrap();
        assert_eq!(dvr.segments, 2);
        assert!((dvr.duration - 4.0).abs() < 1e-9);
        assert!(dvr.text.contains("#EXT-X-PLAYLIST-TYPE:VOD"));
        assert!(dvr.text.contains("\nhttps://stream.example/a/b/720p60/1.ts\n"));
        assert!(dvr.text.contains("#EXT-X-BYTERANGE:1200@0"));
        assert!(dvr.text.trim_end().ends_with("#EXT-X-ENDLIST"));
        let start = dvr.start_ms.unwrap();
        assert_eq!(dvr.time_at(2.0), Some(start + 2000));
        assert_eq!(dvr.position_of(start + 10_000), Some(4.0));
    }
}
