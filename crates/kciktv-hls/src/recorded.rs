//! Recorded HLS (VODs, clips, a live rewind snapshot) as one byte stream from any point: segments back to back,
//! each fMP4 one after its init segment. The player's demuxer reads it and seeks by opening it again.

use std::io::{self, Read};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use url::Url;

use crate::error::HlsError;
use crate::vod::{pick_vod_variant, HTTP};

/// Tries for each request before the stream fails.
const TRIES: u32 = 3;

/// Part of a file: offset and length.
type Range = (u64, u64);

#[derive(Clone, Debug, PartialEq)]
pub struct RecordedSegment {
    pub url: String,
    pub range: Option<Range>,
    /// Seconds into the recording.
    pub start: f64,
    pub duration: f64,
    /// Its init segment (an index into [`RecordedPlaylist::maps`]), for fragmented MP4.
    pub map: Option<usize>,
}

/// A finished media playlist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordedPlaylist {
    pub segments: Vec<RecordedSegment>,
    /// Init segments (`EXT-X-MAP`).
    pub maps: Vec<(String, Option<Range>)>,
    /// Seconds.
    pub duration: f64,
}

/// `length[@offset]`; with no offset the part follows the previous one of the same file.
fn byte_range(text: &str, follows: u64) -> Option<Range> {
    let text = text.trim().trim_matches('"');
    let (length, offset) = match text.split_once('@') {
        Some((length, offset)) => (length, Some(offset)),
        None => (text, None),
    };
    let length = length.trim().parse().ok()?;
    let offset = match offset {
        Some(offset) => offset.trim().parse().ok()?,
        None => follows,
    };
    Some((offset, length))
}

/// The value of `name` in an attribute list (`NAME="value",OTHER=x`).
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = list;
    while !rest.is_empty() {
        let (key, after) = rest.split_once('=')?;
        let (value, next) = if let Some(quoted) = after.strip_prefix('"') {
            let close = quoted.find('"')?;
            (&quoted[..close], quoted[close + 1..].trim_start_matches(','))
        } else {
            match after.split_once(',') {
                Some((value, next)) => (value, next),
                None => (after, ""),
            }
        };
        if key.trim().eq_ignore_ascii_case(name) {
            return Some(value);
        }
        rest = next;
    }
    None
}

impl RecordedPlaylist {
    /// Reads a media playlist fetched from `base`.
    pub fn parse(base: &str, text: &str) -> Result<Self, HlsError> {
        let base = Url::parse(base).map_err(|e| HlsError::new("The video address is not valid").caused_by(e))?;
        let absolute = |uri: &str| {
            base.join(uri)
                .map(String::from)
                .map_err(|e| HlsError::new("The video playlist has an address that is not valid").caused_by(e))
        };
        if !text.trim_start().starts_with("#EXTM3U") {
            return Err(HlsError::new("The video playlist is not a playlist"));
        }
        let mut playlist = Self::default();
        let mut length = None;
        let mut range: Option<String> = None;
        let mut map = None;
        // The end of the last part read of each file, for ranges with no offset.
        let mut last: Option<(String, u64)> = None;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some(rest) = line.strip_prefix("#EXTINF:") {
                length = rest.split(',').next().and_then(|d| d.trim().parse::<f64>().ok());
            } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
                range = Some(rest.to_owned());
            } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
                let uri = attribute(rest, "URI").ok_or_else(|| HlsError::new("The video playlist has a broken init segment"))?;
                let range = attribute(rest, "BYTERANGE").and_then(|r| byte_range(r, 0));
                playlist.maps.push((absolute(uri)?, range));
                map = Some(playlist.maps.len() - 1);
            } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
                if attribute(rest, "METHOD").is_some_and(|m| !m.eq_ignore_ascii_case("NONE")) {
                    return Err(HlsError::new("The video is encrypted"));
                }
            } else if line.starts_with("#EXT-X-STREAM-INF") {
                return Err(HlsError::new("The video playlist is a master playlist; pick a variant first"));
            } else if !line.starts_with('#') {
                let url = absolute(line)?;
                let follows = last.as_ref().filter(|(u, _)| *u == url).map_or(0, |(_, end)| *end);
                let range = range.take().and_then(|r| byte_range(&r, follows));
                if let Some((offset, length)) = range {
                    last = Some((url.clone(), offset + length));
                }
                let duration = length.take().unwrap_or(0.0);
                playlist.segments.push(RecordedSegment { url, range, start: playlist.duration, duration, map });
                playlist.duration += duration;
            }
        }
        if playlist.segments.is_empty() {
            return Err(HlsError::new("The video playlist lists nothing to play"));
        }
        Ok(playlist)
    }

    /// The segment holding `seconds` (the first before the start, the last past the end).
    pub fn index_at(&self, seconds: f64) -> usize {
        self.segments.iter().rposition(|s| s.start <= seconds).unwrap_or(0)
    }
}

fn fetch(url: &str, range: Option<Range>) -> io::Result<Box<dyn Read + Send + Sync>> {
    let mut failed = None;
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(400 * attempt as u64));
        }
        let mut request = HTTP.get(url);
        if let Some((offset, length)) = range {
            request = request.set("Range", &format!("bytes={offset}-{}", offset + length.max(1) - 1));
        }
        match request.call() {
            Ok(response) => {
                let body = response.into_reader();
                return Ok(match range {
                    Some((_, length)) => Box::new(body.take(length)),
                    None => body,
                });
            }
            // A missing segment won't come back.
            Err(ureq::Error::Status(code, _)) if (400..500).contains(&code) => {
                return Err(io::Error::other(format!("segment: HTTP {code}")));
            }
            Err(e) => failed = Some(e),
        }
    }
    Err(io::Error::other(failed.map_or_else(|| "segment".into(), |e| format!("segment: {}", e.kind()))))
}

/// The recording's bytes from one segment on (see the module).
pub struct RecordedReader {
    playlist: Arc<RecordedPlaylist>,
    next: usize,
    body: Option<Box<dyn Read + Send + Sync>>,
    /// The init segment last given.
    map: Option<usize>,
}

impl RecordedReader {
    pub fn new(playlist: Arc<RecordedPlaylist>, from: usize) -> Self {
        Self { playlist, next: from, body: None, map: None }
    }
}

impl Read for RecordedReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(body) = &mut self.body {
                let n = body.read(buffer)?;
                if n > 0 || buffer.is_empty() {
                    return Ok(n);
                }
                self.body = None;
            }
            let Some(segment) = self.playlist.segments.get(self.next) else {
                return Ok(0);
            };
            if let Some(map) = segment.map.filter(|m| Some(*m) != self.map) {
                let (url, range) = &self.playlist.maps[map];
                self.body = Some(fetch(url, *range)?);
                self.map = Some(map);
                continue;
            }
            self.body = Some(fetch(&segment.url, segment.range)?);
            self.next += 1;
        }
    }
}

/// A recording at an address (media playlist, or master whose best variant plays); its playlist is read once.
pub struct RecordedStream {
    url: String,
    text: Option<String>,
    playlist: Mutex<Option<Arc<RecordedPlaylist>>>,
}

impl RecordedStream {
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into(), text: None, playlist: Mutex::new(None) }
    }

    /// A playlist already at hand (`text`, read from `url`).
    pub fn from_text(url: impl Into<String>, text: impl Into<String>) -> Self {
        Self { url: url.into(), text: Some(text.into()), playlist: Mutex::new(None) }
    }

    pub fn playlist(&self) -> Result<Arc<RecordedPlaylist>, HlsError> {
        let mut held = self.playlist.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(playlist) = held.as_ref() {
            return Ok(playlist.clone());
        }
        let (mut url, mut text) = match &self.text {
            Some(text) => (self.url.clone(), text.clone()),
            None => (self.url.clone(), get(&self.url)?),
        };
        if text.contains("#EXT-X-STREAM-INF") {
            url = pick_vod_variant(&url, &text, 0)?.media_url;
            text = get(&url)?;
        }
        let playlist = Arc::new(RecordedPlaylist::parse(&url, &text)?);
        *held = Some(playlist.clone());
        Ok(playlist)
    }

    /// The bytes from the segment holding `seconds` on, and the recording's length.
    pub fn open_at(&self, seconds: f64) -> Result<(RecordedReader, f64), HlsError> {
        let playlist = self.playlist()?;
        let from = playlist.index_at(seconds);
        let duration = playlist.duration;
        Ok((RecordedReader::new(playlist, from), duration))
    }
}

fn get(url: &str) -> Result<String, HlsError> {
    let response = match HTTP.get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            return Err(HlsError::with_detail("Kick refused the video playlist", format!("HTTP {code}")))
        }
        Err(ureq::Error::Transport(transport)) => return Err(crate::net::transport_error(transport)),
    };
    let mut text = String::new();
    response
        .into_reader()
        .take(16 << 20)
        .read_to_string(&mut text)
        .map_err(|e| HlsError::new("The video playlist could not be read").caused_by(e))?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_segments_ranges_and_init_segments() {
        let text = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"700@0\"\n\
            #EXTINF:2.000,\n#EXT-X-BYTERANGE:1000@700\nall.mp4\n\
            #EXTINF:2.500,\n#EXT-X-BYTERANGE:1200\nall.mp4\n\
            #EXT-X-DISCONTINUITY\n#EXTINF:1.5,\nhttps://other.example/x.ts\n#EXT-X-ENDLIST\n";
        let playlist = RecordedPlaylist::parse("https://cdn.example/v/a/index.m3u8?t=1", text).unwrap();
        assert_eq!(playlist.segments.len(), 3);
        assert_eq!(playlist.maps, vec![("https://cdn.example/v/a/init.mp4".into(), Some((0, 700)))]);
        assert_eq!(playlist.segments[0].range, Some((700, 1000)));
        assert_eq!(playlist.segments[1].range, Some((1700, 1200)));
        assert_eq!(playlist.segments[1].url, "https://cdn.example/v/a/all.mp4");
        assert_eq!(playlist.segments[2].url, "https://other.example/x.ts");
        assert!((playlist.duration - 6.0).abs() < 1e-9);
        assert!((playlist.segments[2].start - 4.5).abs() < 1e-9);
        assert_eq!(playlist.index_at(0.0), 0);
        assert_eq!(playlist.index_at(2.0), 1);
        assert_eq!(playlist.index_at(4.4), 1);
        assert_eq!(playlist.index_at(100.0), 2);
        assert_eq!(playlist.index_at(-1.0), 0);
    }

    #[test]
    fn refuses_what_it_cannot_play() {
        let base = "https://cdn.example/index.m3u8";
        let encrypted = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:2,\na.ts\n";
        assert!(RecordedPlaylist::parse(base, encrypted).is_err());
        assert!(RecordedPlaylist::parse(base, "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n").is_err());
        assert!(RecordedPlaylist::parse(base, "#EXTM3U\n").is_err());
        let open = "#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:2,\na.ts\n";
        assert_eq!(RecordedPlaylist::parse(base, open).unwrap().segments.len(), 1);
    }
}
