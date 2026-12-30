//! Reads Amazon IVS low-latency HLS (Kick, Twitch) as one MPEG-TS stream from the live edge.
//! In-progress segments are prefetch lines (#EXT-X-PREFETCH, #EXT-X-TWITCH-PREFETCH) that stream as they are
//! made; tracking by sequence number keeps one from being read twice. Twitch's stitched adverts are skipped.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use regex::Regex;
use url::Url;

use crate::abr::{Abr, Rung, SegmentSample};
use crate::error::HlsError;
use crate::fmp4_ts::Fmp4ToTs;
use crate::net::{parse_date_time, transport_error};
use crate::platform::PlatformKind;

pub type LogFn = Box<dyn Fn(&str) + Send>;
pub type QualityFn = Box<dyn Fn(i32) + Send>;
pub type QualitiesFn = Box<dyn Fn(&[i32]) + Send>;
/// Each height the master offers with its best frame rate (0 when unknown), best first.
pub type RenditionsFn = Box<dyn Fn(&[(i32, f32)]) + Send>;
pub type SegmentReadFn = Box<dyn FnMut(&SegmentTiming) + Send>;

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub sequence: i64,
    pub address: Url,
    pub advert: bool,
    pub prefetch: bool,
    pub duration: f64,
    pub start: Option<DateTime<Utc>>,
    /// The init segment of a fragmented MP4 stream (#EXT-X-MAP); None for MPEG-TS.
    pub map: Option<Url>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct MediaPlaylist {
    pub segments: Vec<Segment>,
}

impl MediaPlaylist {
    pub fn has_prefetch(&self) -> bool {
        self.segments.last().is_some_and(|segment| segment.prefetch)
    }
}

/// Byte arrival against the playlist's broadcast clock (s): first byte vs the segment's start, last vs its end.
#[derive(Clone, Debug, PartialEq)]
pub struct SegmentTiming {
    pub segment: Segment,
    pub bytes: i64,
    pub first_byte_late: f64,
    pub last_byte_late: f64,
}

/// Quick start reads two small segments first; `maximum_height` 0 is no limit; `adaptive` outlives reconnections.
pub struct IvsOptions {
    pub log: Option<LogFn>,
    pub use_prefetch: bool,
    pub quick_start_height: i32,
    pub maximum_height: i32,
    pub quality_changed: Option<QualityFn>,
    pub qualities_found: Option<QualitiesFn>,
    pub adaptive: Option<Arc<Mutex<Abr>>>,
    /// Read through the proxy set with [`set_proxy`] (when there is one).
    pub via_proxy: bool,
}

impl Default for IvsOptions {
    fn default() -> Self {
        Self {
            log: None,
            use_prefetch: true,
            quick_start_height: 0,
            maximum_height: 0,
            quality_changed: None,
            qualities_found: None,
            adaptive: None,
            via_proxy: false,
        }
    }
}

const RESTART_GAP: i64 = 30;
/// A segment read waiting this long waited on the encoder, not the connection (see `idle`).
const IDLE_READ: Duration = Duration::from_millis(60);
const MAX_REFUSALS: i32 = 8;
const TEXT_TIMEOUT: Duration = Duration::from_secs(20);

static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .redirects(50)
        .build()
});

/// The same agent through the app's proxy, when one is set.
static PROXIED: RwLock<Option<ureq::Agent>> = RwLock::new(None);

/// Routes `via_proxy` streams opened from now on through `proxy` (socks5:// or http://); `None` drops it.
pub fn set_proxy(proxy: Option<&str>) -> Result<(), String> {
    let agent = match proxy {
        Some(url) => {
            let proxy = ureq::Proxy::new(url).map_err(|e| e.to_string())?;
            Some(
                ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(10))
                    .timeout_read(Duration::from_secs(20))
                    .redirects(50)
                    .proxy(proxy)
                    .build(),
            )
        }
        None => None,
    };
    *PROXIED.write().unwrap() = agent;
    Ok(())
}

pub fn proxy_set() -> bool {
    PROXIED.read().unwrap().is_some()
}

pub(crate) fn agent(via_proxy: bool) -> ureq::Agent {
    if via_proxy {
        if let Some(agent) = PROXIED.read().unwrap().clone() {
            return agent;
        }
    }
    HTTP.clone()
}

static ATTRIBUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(?:^|,)([A-Z0-9-]+)=(?:"([^"]*)"|([^,]*))"#).unwrap());

pub struct IvsLowLatencyHlsStream {
    platform: PlatformKind,
    agent: ureq::Agent,
    master: Url,
    user_agent: String,
    use_prefetch: bool,
    quick_start_height: i32,
    maximum_height: i32,
    log: Option<LogFn>,
    quality_changed: Option<QualityFn>,
    qualities_found: Option<QualitiesFn>,
    renditions_found: Option<RenditionsFn>,
    segment_read: Option<SegmentReadFn>,
    ready: VecDeque<Segment>,
    media: Option<Url>,
    upgrade_media: Option<Url>,
    master_playlist: Option<String>,
    pending: Option<Receiver<anyhow::Result<MediaPlaylist>>>,
    next: i64,
    refusals: i32,
    segment_body: Option<Box<dyn Read + Send + Sync>>,
    current: Option<Segment>,
    first_byte_at: DateTime<Utc>,
    segment_bytes: i64,
    finished_at_quick_start: i32,
    /// Fragmented MP4 segments are turned into MPEG-TS; the init they were read with.
    remux: Option<Fmp4ToTs>,
    init: Option<Url>,
    output: Vec<u8>,
    output_at: usize,
    adaptive: Option<Arc<Mutex<Abr>>>,
    /// When the segment being read was asked for.
    opened_at: Instant,
    /// Of the time since, the part spent waiting on the connection (the rest is the pulling player's).
    network: Duration,
    /// Of that, reads that waited long for their bytes (at the live edge: the encoder not having made them).
    idle: Duration,
    /// The last segment read to its end, and (after a switch of rendition) the one to go on after.
    last_read: Option<i64>,
    switch_from: Option<i64>,
    /// When this reader started (the controller's clock).
    born: Instant,
}

impl IvsLowLatencyHlsStream {
    pub fn new(
        platform: PlatformKind,
        master_url: &str,
        user_agent: &str,
        options: IvsOptions,
    ) -> anyhow::Result<Self> {
        let master = Url::parse(master_url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .ok_or_else(|| anyhow::anyhow!("A {platform} IVS playlist address is required."))?;
        Ok(Self {
            platform,
            agent: agent(options.via_proxy),
            master,
            user_agent: user_agent.to_owned(),
            use_prefetch: options.use_prefetch,
            quick_start_height: options.quick_start_height.max(0),
            maximum_height: options.maximum_height.max(0),
            log: options.log,
            quality_changed: options.quality_changed,
            qualities_found: options.qualities_found,
            renditions_found: None,
            segment_read: None,
            ready: VecDeque::new(),
            media: None,
            upgrade_media: None,
            master_playlist: None,
            pending: None,
            next: -1,
            refusals: 0,
            segment_body: None,
            current: None,
            first_byte_at: Utc::now(),
            segment_bytes: 0,
            finished_at_quick_start: 0,
            remux: None,
            init: None,
            output: Vec::new(),
            output_at: 0,
            adaptive: options.adaptive,
            opened_at: Instant::now(),
            network: Duration::ZERO,
            idle: Duration::ZERO,
            last_read: None,
            switch_from: None,
            born: Instant::now(),
        })
    }

    /// Called on the reading thread as each segment has been read to its end.
    pub fn set_segment_read(&mut self, handler: SegmentReadFn) {
        self.segment_read = Some(handler);
    }

    /// Receives each height's frame rate when the master is read (set before the first read).
    pub fn set_renditions_found(&mut self, handler: RenditionsFn) {
        self.renditions_found = Some(handler);
    }

    fn name(&self) -> String {
        self.platform.to_string().to_lowercase()
    }

    fn log(&self, text: &str) {
        if let Some(log) = &self.log {
            log(text);
        }
    }

    fn next_playlist(&mut self) -> anyhow::Result<MediaPlaylist> {
        match self.pending.take() {
            Some(pending) => pending
                .recv()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("The playlist read stopped."))),
            None => self.load(),
        }
    }

    /// Refetches the media playlist on its own thread so the next address is ready when the segment ends.
    fn start_pending(&mut self) {
        let Some(media) = self.media.clone() else { return };
        let (sender, receiver) = mpsc::channel();
        let (platform, user_agent, use_prefetch) = (self.platform, self.user_agent.clone(), self.use_prefetch);
        let agent = self.agent.clone();
        std::thread::spawn(move || {
            let result =
                text(&agent, platform, &media, &user_agent).and_then(|text| parse_media(&media, &text, use_prefetch));
            let _ = sender.send(result);
        });
        self.pending = Some(receiver);
    }

    fn load(&mut self) -> anyhow::Result<MediaPlaylist> {
        let media = match self.media.clone() {
            Some(media) => media,
            None => {
                let master = text(&self.agent, self.platform, &self.master, &self.user_agent)?;
                if let Some(found) = &self.qualities_found {
                    found(&available_heights(&master));
                }
                if let Some(found) = &self.renditions_found {
                    found(&frame_rates(&master));
                }
                if let Some(abr) = &self.adaptive {
                    // Auto: the rendition the controller holds (the best allowed at first).
                    let mut abr = abr.lock().unwrap();
                    abr.set_ladder(&rungs(&master));
                    self.maximum_height = abr.height();
                }
                let quick_start = if self.maximum_height > 0 {
                    self.quick_start_height.min(self.maximum_height)
                } else {
                    self.quick_start_height
                };
                let media = select_media(self.platform, &self.master, &master, quick_start)?;
                self.report_quality(&master, &media);
                if self.quick_start_height > 0 {
                    let best = select_media(self.platform, &self.master, &master, self.maximum_height)?;
                    if best != media {
                        self.upgrade_media = Some(best);
                        let target = if self.maximum_height > 0 {
                            format!("up to {}p", self.maximum_height)
                        } else {
                            "at the best available picture".to_owned()
                        };
                        self.log(&format!(
                            "{} ll-hls: quick start at up to {quick_start}p; higher picture {target} is prepared",
                            self.name()
                        ));
                    }
                }
                self.master_playlist = Some(master);
                self.media = Some(media.clone());
                media
            }
        };
        parse_media(
            &media,
            &text(&self.agent, self.platform, &media, &self.user_agent)?,
            self.use_prefetch,
        )
    }

    /// Opens a segment; false where the server refused it.
    fn open(&mut self, segment: &Segment) -> anyhow::Result<bool> {
        let sent = Utc::now();
        let response = match self
            .agent
            .get(segment.address.as_str())
            .set("User-Agent", &self.user_agent)
            .call()
        {
            Ok(response) => {
                crate::clock::note(response.header("Date"), sent, Utc::now());
                response
            }
            Err(ureq::Error::Status(code, _)) => {
                self.refusals += 1;
                if self.refusals > MAX_REFUSALS {
                    return Err(HlsError::with_detail(
                        format!("{} refused a stream segment", self.platform),
                        format!("HTTP {code}"),
                    )
                    .into());
                }
                self.log(&format!(
                    "{} ll-hls: segment {} refused (HTTP {code}); the playlist is read again",
                    self.name(),
                    segment.sequence
                ));
                return Ok(false);
            }
            Err(ureq::Error::Transport(transport)) => return Err(transport_error(transport).into()),
        };

        self.refusals = 0;
        match &segment.map {
            Some(map) if self.init.as_ref() != Some(map) => {
                let init = bytes(&self.agent, self.platform, map, &self.user_agent)?;
                let remux = self.remux.get_or_insert_with(Fmp4ToTs::new);
                remux.set_init(&init)?;
                if self.init.is_none() {
                    self.log(&format!("{} ll-hls: fragmented MP4, turned into MPEG-TS", self.name()));
                }
                self.init = Some(map.clone());
            }
            Some(_) => {}
            None => {
                self.remux = None;
                self.init = None;
            }
        }
        if let Some(remux) = &mut self.remux {
            remux.end_segment();
        }
        self.segment_body = Some(response.into_reader());
        self.current = Some(segment.clone());
        self.segment_bytes = 0;
        self.opened_at = Instant::now();
        self.network = Duration::ZERO;
        self.idle = Duration::ZERO;
        Ok(true)
    }

    /// Queues what the playlist has past what was already read; the number of segments queued.
    fn take(&mut self, playlist: &MediaPlaylist) -> usize {
        let Some(newest) = playlist.segments.last() else {
            return 0;
        };

        // A stream the streamer started again numbers its segments from nothing.
        if self.next < 0 || newest.sequence < self.next - RESTART_GAP {
            let mut start = start_sequence(playlist);
            // After a switch of rendition: on from the segment after the last one read (renditions share their
            // numbering), so none is played twice; the live edge when the numbers don't line up.
            if let Some(after) = self.switch_from.take() {
                let has = |sequence: i64| playlist.segments.iter().any(|s| s.sequence == sequence);
                if has(after + 1) || has(after) {
                    start = start.max(after + 1);
                }
            }
            let text = if self.next < 0 {
                let making = if playlist.has_prefetch() {
                    ", still being made"
                } else {
                    ""
                };
                format!("{} ll-hls: from the live edge, segment {start}{making}", self.name())
            } else {
                format!(
                    "{} ll-hls: the stream numbers its segments again; from the live edge, segment {start}",
                    self.name()
                )
            };
            self.log(&text);
            self.next = start;
        }

        let mut taken = 0;
        for segment in &playlist.segments {
            if segment.sequence < self.next {
                continue;
            }
            if taken == 0 && segment.sequence > self.next {
                self.log(&format!(
                    "{} ll-hls: {} segment(s) left the playlist before they were read",
                    self.name(),
                    segment.sequence - self.next
                ));
            }
            self.ready.push_back(segment.clone());
            self.next = segment.sequence + 1;
            taken += 1;
        }
        taken
    }

    fn finish_segment(&mut self) {
        let late = self.current.as_ref().and_then(|s| {
            s.start
                .map(|start| seconds(crate::clock::now() - (start + from_seconds(s.duration))))
        });
        if let (Some(segment), Some(handler)) = (&self.current, &mut self.segment_read) {
            if let (Some(start), Some(late)) = (segment.start, late) {
                handler(&SegmentTiming {
                    segment: segment.clone(),
                    bytes: self.segment_bytes,
                    first_byte_late: seconds(self.first_byte_at - start),
                    last_byte_late: late,
                });
            }
        }
        // Auto: the controller hears how the segment came (not the quick-start one).
        let switch = match (&self.adaptive, &self.current) {
            (Some(abr), Some(segment)) if self.upgrade_media.is_none() && self.segment_bytes > 0 => {
                let download_secs = self.opened_at.elapsed().as_secs_f64();
                let sample = SegmentSample {
                    bytes: self.segment_bytes,
                    download_secs,
                    duration: segment.duration,
                    prefetch: segment.prefetch,
                    late_secs: late,
                    held_secs: (download_secs - self.network.as_secs_f64()).max(0.),
                    idle_secs: self.idle.as_secs_f64(),
                };
                abr.lock()
                    .unwrap()
                    .on_segment(sample, self.born.elapsed().as_secs_f64())
            }
            _ => None,
        };
        if let Some(segment) = &self.current {
            self.last_read = Some(segment.sequence);
        }
        self.close_segment();
        // A new maximum chosen while playing (not during the quick start, which picks its own).
        let forced = match &self.adaptive {
            Some(abr) if self.upgrade_media.is_none() => abr.lock().unwrap().take_forced(),
            _ => None,
        };
        if let Some(height) = forced.or(switch) {
            self.switch_rendition(height);
        }

        // One quick-start segment (2-4 s, from a key frame) starts the decoder; the next playlist then begins at the
        // same live edge in the best variant, on the same clock.
        if self.upgrade_media.is_some() {
            self.finished_at_quick_start += 1;
            if self.finished_at_quick_start >= 1 {
                let better = self.upgrade_media.take().unwrap();
                self.media = Some(better.clone());
                self.ready.clear();
                self.next = -1;
                self.pending = None;
                if let Some(master) = self.master_playlist.clone() {
                    self.report_quality(&master, &better);
                }
                self.log(&format!(
                    "{} ll-hls: moving from the quick-start picture to the best available picture",
                    self.name()
                ));
            }
        }
    }

    /// Reads the rendition for `height` from the next segment on (Auto).
    fn switch_rendition(&mut self, height: i32) {
        let Some(master) = self.master_playlist.clone() else {
            return;
        };
        let Ok(media) = select_media(self.platform, &self.master, &master, height) else {
            return;
        };
        self.maximum_height = height;
        if self.media.as_ref() == Some(&media) {
            return;
        }
        self.log(&format!("{} ll-hls: auto quality: {height}p", self.name()));
        self.media = Some(media.clone());
        self.ready.clear();
        self.next = -1;
        self.switch_from = self.last_read;
        self.pending = None;
        self.report_quality(&master, &media);
    }

    fn report_quality(&self, master: &str, media: &Url) {
        let height = media_height(&self.master, master, media);
        if height > 0 {
            if let Some(changed) = &self.quality_changed {
                changed(height);
            }
        }
    }

    fn close_segment(&mut self) {
        self.segment_body = None;
        self.current = None;
    }

    fn read_inner(&mut self, buffer: &mut [u8]) -> anyhow::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            if self.output_at < self.output.len() {
                let count = buffer.len().min(self.output.len() - self.output_at);
                buffer[..count].copy_from_slice(&self.output[self.output_at..self.output_at + count]);
                self.output_at += count;
                return Ok(count);
            }
            if let Some(body) = &mut self.segment_body {
                let asked = Instant::now();
                let read = body.read(buffer)?;
                let took = asked.elapsed();
                self.network += took;
                // Bytes flowing come in a few milliseconds a read, however slow the connection; a read that
                // waits longer waits for bytes the encoder hasn't made yet.
                if took >= IDLE_READ {
                    self.idle += took;
                }
                if read > 0 {
                    if self.segment_bytes == 0 {
                        self.first_byte_at = crate::clock::now();
                    }
                    self.segment_bytes += read as i64;
                    let Some(remux) = &mut self.remux else { return Ok(read) };
                    remux.push(&buffer[..read])?;
                    self.output = remux.take_output();
                    self.output_at = 0;
                    continue;
                }
                self.finish_segment();
            }

            let Some(next) = self.ready.pop_front() else {
                let playlist = self.next_playlist()?;
                if self.take(&playlist) == 0 {
                    std::thread::sleep(poll_delay(&playlist));
                }
                continue;
            };
            if next.advert {
                continue;
            }

            if self.ready.is_empty() && self.pending.is_none() {
                self.start_pending();
            }

            if !self.open(&next)? {
                // Gone before it was asked for: a CDN edge behind the playlist, or a segment that has
                // left its window. The playlist is read again from that number.
                self.ready.clear();
                self.next = next.sequence;
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

impl Read for IvsLowLatencyHlsStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_inner(buffer)
            .map_err(|error| match error.downcast::<io::Error>() {
                Ok(io) => io,
                Err(other) => io::Error::other(other),
            })
    }
}

fn text(agent: &ureq::Agent, platform: PlatformKind, address: &Url, user_agent: &str) -> anyhow::Result<String> {
    Ok(String::from_utf8_lossy(&bytes(agent, platform, address, user_agent)?).into_owned())
}

fn bytes(agent: &ureq::Agent, platform: PlatformKind, address: &Url, user_agent: &str) -> anyhow::Result<Vec<u8>> {
    let sent = Utc::now();
    let response = match agent
        .get(address.as_str())
        .set("User-Agent", user_agent)
        .timeout(TEXT_TIMEOUT)
        .call()
    {
        Ok(response) => {
            crate::clock::note(response.header("Date"), sent, Utc::now());
            response
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(HlsError::with_detail(
                format!("{platform} refused the stream playlist"),
                format!("HTTP {code}"),
            )
            .into())
        }
        Err(ureq::Error::Transport(transport)) => return Err(transport_error(transport).into()),
    };
    let mut body = Vec::new();
    response.into_reader().read_to_end(&mut body)?;
    Ok(body)
}

fn seconds(delta: TimeDelta) -> f64 {
    delta
        .num_microseconds()
        .map_or(delta.num_seconds() as f64, |micros| micros as f64 / 1e6)
}

fn from_seconds(value: f64) -> TimeDelta {
    TimeDelta::microseconds((value * 1e6).round() as i64)
}

/// Where reading starts: the first segment still being made, or else the newest finished one.
pub fn start_sequence(playlist: &MediaPlaylist) -> i64 {
    playlist
        .segments
        .iter()
        .find(|segment| segment.prefetch)
        .or(playlist.segments.last())
        .map_or(0, |segment| segment.sequence)
}

fn poll_delay(playlist: &MediaPlaylist) -> Duration {
    // The next prefetch line appears as soon as a segment is finished.
    if playlist.has_prefetch() {
        return Duration::from_millis(250);
    }
    let seconds = playlist
        .segments
        .last()
        .map(|s| s.duration)
        .filter(|d| *d > 0.0)
        .unwrap_or(2.0);
    Duration::from_millis((seconds * 500.0).clamp(250.0, 2_500.0) as u64)
}

/// The best master variant at or below `maximum_height` (else the smallest); a media playlist is kept as is.
pub fn select_media(platform: PlatformKind, master: &Url, playlist: &str, maximum_height: i32) -> anyhow::Result<Url> {
    let lines = lines(playlist);
    let mut best: Option<Url> = None;
    let mut best_score = i64::MIN;
    let mut smallest: Option<Url> = None;
    let mut smallest_height = i32::MAX;
    for i in 0..lines.len().saturating_sub(1) {
        if !starts_with_ignore_case(lines[i], "#EXT-X-STREAM-INF:") {
            continue;
        }
        let address = lines[i + 1].trim();
        if address.is_empty() || address.starts_with('#') {
            continue;
        }
        let bandwidth = attribute_number(lines[i], "BANDWIDTH");
        let height = resolution_height(lines[i]);
        let upper = lines[i].to_ascii_uppercase();
        let source = upper.contains("VIDEO=\"CHUNKED\"") || upper.contains("NAME=\"CHUNKED\"");
        let candidate = master.join(address)?;
        if height > 0 && height < smallest_height {
            smallest = Some(candidate.clone());
            smallest_height = height;
        }
        if maximum_height > 0 && height > maximum_height {
            continue;
        }
        let score = bandwidth + if source { 1_000_000_000 } else { 0 };
        if score > best_score {
            best = Some(candidate);
            best_score = score;
        }
    }

    if best.is_none() && lines.iter().any(|line| starts_with_ignore_case(line, "#EXTINF:")) {
        return Ok(master.clone());
    }
    best.or(smallest)
        .ok_or_else(|| HlsError::new(format!("{platform} did not return a stream playlist.")).into())
}

/// The advertised height of the selected master variant, if it has one.
pub fn media_height(master: &Url, playlist: &str, media: &Url) -> i32 {
    let lines = lines(playlist);
    for i in 0..lines.len().saturating_sub(1) {
        if !starts_with_ignore_case(lines[i], "#EXT-X-STREAM-INF:") {
            continue;
        }
        let address = lines[i + 1].trim();
        if address.is_empty() || address.starts_with('#') {
            continue;
        }
        if master.join(address).is_ok_and(|url| &url == media) {
            return resolution_height(lines[i]);
        }
    }
    0
}

/// Every rendition of a live master with a height: its height and advertised bitrate.
pub fn rungs(playlist: &str) -> Vec<Rung> {
    lines(playlist)
        .into_iter()
        .filter(|line| starts_with_ignore_case(line, "#EXT-X-STREAM-INF:"))
        .map(|line| Rung {
            height: resolution_height(line),
            bandwidth: attribute_number(line, "BANDWIDTH"),
        })
        .filter(|rung| rung.height > 0)
        .collect()
}

/// Each advertised height with the best frame rate offered at it (0 when none), highest first.
pub fn frame_rates(playlist: &str) -> Vec<(i32, f32)> {
    let mut rates: Vec<(i32, f32)> = Vec::new();
    for line in lines(playlist)
        .into_iter()
        .filter(|line| starts_with_ignore_case(line, "#EXT-X-STREAM-INF:"))
    {
        let height = resolution_height(line);
        if height <= 0 {
            continue;
        }
        let fps = frame_rate(line);
        match rates.iter_mut().find(|(h, _)| *h == height) {
            Some((_, best)) => *best = best.max(fps),
            None => rates.push((height, fps)),
        }
    }
    rates.sort_unstable_by_key(|r| std::cmp::Reverse(r.0));
    rates
}

/// A variant's frame rate: its FRAME-RATE, else the one its rendition name carries ("720p60"), else 0.
fn frame_rate(stream_info: &str) -> f32 {
    let attributes = attributes(stream_info);
    if let Some(rate) = attributes
        .get("FRAME-RATE")
        .and_then(|r| r.trim().parse::<f32>().ok())
        .filter(|r| *r > 0.0)
    {
        return rate;
    }
    ["VIDEO", "NAME"]
        .iter()
        .filter_map(|key| attributes.get(*key))
        .find_map(|name| {
            let (_, rate) = name.split_once(['p', 'P'])?;
            rate.parse::<f32>().ok().filter(|r| *r > 0.0)
        })
        .unwrap_or(0.0)
}

/// The exact picture heights advertised by a live master, highest first.
pub fn available_heights(playlist: &str) -> Vec<i32> {
    let mut heights: Vec<i32> = lines(playlist)
        .into_iter()
        .filter(|line| starts_with_ignore_case(line, "#EXT-X-STREAM-INF:"))
        .map(resolution_height)
        .filter(|height| *height > 0)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    heights
}

fn resolution_height(stream_info: &str) -> i32 {
    let attributes = attributes(stream_info);
    let Some(resolution) = attributes.get("RESOLUTION") else {
        return 0;
    };
    let Some(marker) = resolution.rfind('x') else { return 0 };
    resolution[marker + 1..].trim().parse().unwrap_or(0)
}

/// The segments of a media playlist with whether each is an advert.
pub fn inspect_media(media: &Url, playlist: &str) -> anyhow::Result<Vec<(String, bool)>> {
    Ok(parse_media(media, playlist, true)?
        .segments
        .into_iter()
        .map(|segment| (segment.address.to_string(), segment.advert))
        .collect())
}

pub fn parse_media(media: &Url, playlist: &str, use_prefetch: bool) -> anyhow::Result<MediaPlaylist> {
    let lines = lines(playlist);
    let mut adverts: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
    let mut sequence: i64 = 0;
    for line in &lines {
        if starts_with_ignore_case(line, "#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(first) = after_colon(line).trim().parse::<i64>() {
                sequence = first;
                continue;
            }
        }
        if !starts_with_ignore_case(line, "#EXT-X-DATERANGE:") || !is_advert_range(line) {
            continue;
        }
        let attributes = attributes(line);
        let Some(start) = attributes
            .get("START-DATE")
            .and_then(|text| parse_date_time(text, true))
        else {
            continue;
        };
        let end = match attributes.get("END-DATE").and_then(|text| parse_date_time(text, true)) {
            Some(end) => end,
            None => match attributes
                .get("DURATION")
                .and_then(|text| text.trim().parse::<f64>().ok())
            {
                Some(seconds) => start + from_seconds(seconds),
                None => start,
            },
        };
        adverts.push((start, end));
    }

    let mut result: Vec<Segment> = Vec::new();
    let mut prefetch: Vec<Url> = Vec::new();
    let mut date: Option<DateTime<Utc>> = None;
    let mut duration = 0.0;
    let mut advert_title = false;
    let mut map: Option<Url> = None;
    for raw in &lines {
        let line = raw.trim();
        if starts_with_ignore_case(line, "#EXT-X-MAP:") {
            map = attributes(line)
                .get("URI")
                .filter(|uri| !uri.is_empty())
                .map(|uri| media.join(uri))
                .transpose()?;
        } else if starts_with_ignore_case(line, "#EXT-X-PROGRAM-DATE-TIME:") {
            date = parse_date_time(after_colon(line), true);
        } else if starts_with_ignore_case(line, "#EXTINF:") {
            let comma = line.find(',');
            let length = comma.map_or(&line[8..], |comma| &line[8..comma]);
            duration = length.trim().parse::<f64>().unwrap_or(0.0);
            let title = comma.map_or("", |comma| line[comma + 1..].trim());
            advert_title = starts_with_ignore_case(title, "Amazon|");
        } else if starts_with_ignore_case(line, "#EXT-X-PREFETCH:")
            || starts_with_ignore_case(line, "#EXT-X-TWITCH-PREFETCH:")
        {
            let address = after_colon(line).trim();
            if !address.is_empty() {
                prefetch.push(media.join(address)?);
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            // A segment without its own date follows on from the one before it.
            let at = date.or_else(|| {
                result
                    .last()
                    .and_then(|previous| previous.start.map(|start| start + from_seconds(previous.duration)))
            });
            let in_advert_range =
                at.is_some_and(|when| adverts.iter().any(|(start, end)| when >= *start && when < *end));
            result.push(Segment {
                sequence: sequence + result.len() as i64,
                address: media.join(line)?,
                advert: advert_title || in_advert_range,
                prefetch: false,
                duration,
                start: at,
                map: map.clone(),
            });
            advert_title = false;
            date = None;
            duration = 0.0;
        }
    }

    if use_prefetch && !prefetch.is_empty() {
        // A segment still being made is taken to be as long as the last finished one and to follow it.
        // Twitch lists the prefetch of an advert break while it lasts, so these share its advert flag.
        let last = result.last().cloned();
        let length = last.as_ref().map(|s| s.duration).filter(|d| *d > 0.0).unwrap_or(2.0);
        let mut start = last
            .as_ref()
            .and_then(|s| s.start.map(|start| start + from_seconds(s.duration)));
        let advert = last.as_ref().is_some_and(|s| s.advert);
        for address in prefetch {
            result.push(Segment {
                sequence: sequence + result.len() as i64,
                address,
                advert,
                prefetch: true,
                duration: length,
                start,
                map: map.clone(),
            });
            start = start.map(|start| start + from_seconds(length));
        }
    }

    Ok(MediaPlaylist { segments: result })
}

fn is_advert_range(line: &str) -> bool {
    let upper = line.to_ascii_uppercase();
    upper.contains("CLASS=\"TWITCH-STITCHED-AD\"") || upper.contains("ID=\"STITCHED-AD-")
}

fn attributes(line: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    let Some(colon) = line.find(':') else { return values };
    for found in ATTRIBUTE.captures_iter(&line[colon + 1..]) {
        let value = found.get(2).or(found.get(3)).map_or("", |m| m.as_str());
        values.insert(found[1].to_ascii_uppercase(), value.to_owned());
    }
    values
}

fn attribute_number(line: &str, name: &str) -> i64 {
    attributes(line)
        .get(name)
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

fn lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty())
        .collect()
}

fn after_colon(line: &str) -> &str {
    line.find(':').map_or(line, |colon| &line[colon + 1..])
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KICK_PLAYLIST: &str = "#EXTM3U
#EXT-X-TARGETDURATION:6
#EXT-X-MEDIA-SEQUENCE:100
#EXT-X-PROGRAM-DATE-TIME:2026-09-16T12:00:00Z
#EXTINF:2.000,live
a.ts
#EXT-X-PROGRAM-DATE-TIME:2026-09-16T12:00:02Z
#EXTINF:2.000,live
b.ts
#EXT-X-PREFETCH:https://cdn.example/c.ts
#EXT-X-PREFETCH:https://cdn.example/d.ts
";

    const MASTER: &str = "#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=400000,RESOLUTION=640x360,NAME=\"360p\"
360p/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1800000,RESOLUTION=1280x720,NAME=\"720p\"
720p/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4400000,RESOLUTION=1920x1080,VIDEO=\"chunked\",NAME=\"chunked\"
1080p/index.m3u8
";

    #[test]
    fn frame_rates_per_height() {
        let kick = "#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=8741253,RESOLUTION=1920x1080,VIDEO=\"chunked\",FRAME-RATE=60.000
a.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=3422999,RESOLUTION=1280x720,VIDEO=\"720p60\",FRAME-RATE=60.000
b.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720,VIDEO=\"720p30\",FRAME-RATE=30.000
c.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1427999,RESOLUTION=852x480,VIDEO=\"480p30\"
d.m3u8
";
        assert_eq!(frame_rates(kick), vec![(1080, 60.0), (720, 60.0), (480, 30.0)]);
        assert_eq!(frame_rates(MASTER), vec![(1080, 0.0), (720, 0.0), (360, 0.0)]);
        // Two 720p renditions: the 60 fps one is read.
        let master = Url::parse("https://video.example/master.m3u8").unwrap();
        assert_eq!(
            select_media(PlatformKind::Kick, &master, kick, 720).unwrap().as_str(),
            "https://video.example/b.m3u8"
        );
    }

    fn at(text: &str) -> DateTime<Utc> {
        parse_date_time(text, true).unwrap()
    }

    #[test]
    fn twitch_adverts_left_out() {
        let segments = inspect_media(
            &Url::parse("https://video.example/live/index.m3u8").unwrap(),
            "#EXTM3U\r\n#EXT-X-TARGETDURATION:5\r\n\
             #EXT-X-DATERANGE:ID=\"stitched-ad-1\",CLASS=\"twitch-stitched-ad\",START-DATE=\"2026-09-16T12:00:00Z\",DURATION=30\r\n\
             #EXT-X-PROGRAM-DATE-TIME:2026-09-16T12:00:02Z\r\n#EXTINF:2.0,Amazon|advert\r\nad.ts\r\n\
             #EXT-X-PROGRAM-DATE-TIME:2026-09-16T12:00:31Z\r\n#EXTINF:2.0,\r\nprogramme.ts\r\n",
        )
        .unwrap();
        assert_eq!(
            segments,
            vec![
                ("https://video.example/live/ad.ts".to_owned(), true),
                ("https://video.example/live/programme.ts".to_owned(), false),
            ]
        );
    }

    #[test]
    fn prefetch_lines_follow_finished_segments() {
        let media = Url::parse("https://video.example/kick/index.m3u8").unwrap();
        let live = parse_media(&media, KICK_PLAYLIST, true).unwrap();
        let shape: Vec<(i64, bool)> = live.segments.iter().map(|s| (s.sequence, s.prefetch)).collect();
        assert_eq!(shape, vec![(100, false), (101, false), (102, true), (103, true)]);
        assert_eq!(live.segments[2].address.as_str(), "https://cdn.example/c.ts");
        assert_eq!(live.segments[2].duration, 2.0);
        assert_eq!(live.segments[2].start, Some(at("2026-09-16T12:00:04Z")));
        assert_eq!(live.segments[3].start, Some(at("2026-09-16T12:00:06Z")));
        assert_eq!(start_sequence(&live), 102);

        let finished = parse_media(&media, KICK_PLAYLIST, false).unwrap();
        assert_eq!(finished.segments.len(), 2);
        assert_eq!(start_sequence(&finished), 101);
        assert_eq!(poll_delay(&finished), Duration::from_millis(1000));
        assert_eq!(poll_delay(&live), Duration::from_millis(250));

        assert_eq!(
            select_media(PlatformKind::Kick, &media, KICK_PLAYLIST, 0).unwrap(),
            media
        );
    }

    #[test]
    fn init_segment_carried() {
        let media = Url::parse("https://video.example/live/index.m3u8").unwrap();
        let playlist = parse_media(
            &media,
            "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:3\n#EXT-X-MAP:URI=\"init.mp4?x=1\"\n#EXTINF:2.0,live\na.mp4\n\
             #EXT-X-TWITCH-PREFETCH:https://video.example/live/b.mp4\n",
            true,
        )
        .unwrap();
        let init = Some(Url::parse("https://video.example/live/init.mp4?x=1").unwrap());
        assert!(playlist.segments.iter().all(|s| s.map == init));
        let ts = parse_media(&media, KICK_PLAYLIST, true).unwrap();
        assert!(ts.segments.iter().all(|s| s.map.is_none()));
    }

    #[test]
    fn twitch_prefetch_shares_advert_break() {
        let media = Url::parse("https://video.example/live/index.m3u8").unwrap();
        let playlist = parse_media(
            &media,
            "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXTINF:2.0,Amazon|advert\nad.ts\n\
             #EXT-X-TWITCH-PREFETCH:https://video.example/live/next.ts\n",
            true,
        )
        .unwrap();
        let shape: Vec<(i64, bool, bool)> = playlist
            .segments
            .iter()
            .map(|s| (s.sequence, s.prefetch, s.advert))
            .collect();
        assert_eq!(shape, vec![(7, false, true), (8, true, true)]);
    }

    #[test]
    fn master_rungs() {
        let master = Url::parse("https://video.example/live/master.m3u8").unwrap();
        let quick = select_media(PlatformKind::Twitch, &master, MASTER, 360).unwrap();
        assert_eq!(quick.as_str(), "https://video.example/live/360p/index.m3u8");
        let best = select_media(PlatformKind::Twitch, &master, MASTER, 0).unwrap();
        assert_eq!(best.as_str(), "https://video.example/live/1080p/index.m3u8");
        let low = select_media(PlatformKind::Twitch, &master, MASTER, 144).unwrap();
        assert_eq!(low, quick);
        assert_eq!(available_heights(MASTER), vec![1080, 720, 360]);
        assert_eq!(
            rungs(MASTER),
            vec![
                Rung {
                    height: 360,
                    bandwidth: 400_000
                },
                Rung {
                    height: 720,
                    bandwidth: 1_800_000
                },
                Rung {
                    height: 1080,
                    bandwidth: 4_400_000
                },
            ]
        );
        assert_eq!(media_height(&master, MASTER, &best), 1080);
        assert!(select_media(PlatformKind::Kick, &master, "#EXTM3U\n", 0).is_err());
    }

    #[test]
    fn addresses_checked() {
        assert!(
            IvsLowLatencyHlsStream::new(PlatformKind::Kick, "ftp://x/a.m3u8", "ua", IvsOptions::default()).is_err()
        );
        assert!(
            IvsLowLatencyHlsStream::new(PlatformKind::Kick, "https://x/a.m3u8", "ua", IvsOptions::default()).is_ok()
        );
    }
}
