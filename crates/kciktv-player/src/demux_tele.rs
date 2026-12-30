//! The input, read by telecine's demuxer: a byte stream (MPEG-TS, fragmented MP4, a sound) or a file it seeks in.
//! A recording gets the stream's bytes as they come.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Result};

use crate::packet::{seconds, Packet};
use crate::player::{AudioTrack, Inner, MediaInfo, VideoTrack};
use crate::queue::Queue;

/// Video packets read while opening, for the frame rate.
const PROBE_FRAMES: usize = 8;
/// Packets read while opening at most, when the video is slow to show up.
const PROBE_PACKETS: usize = 400;

type Reader = Box<dyn Read + Send>;

/// The streams of an input.
pub(crate) type Streams = (MediaInfo, Option<super::demux::VideoSource>, Vec<super::demux::AudioSource>);

/// A file to jump around in (an MP4 over HTTP ranges).
pub(crate) trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}
pub(crate) type File = Box<dyn ReadSeek>;

/// How the input seeks.
enum Seeking {
    /// A recording opened again at a time, and its length.
    Playlist { open: super::demux::Seeker, duration: f64 },
    /// A file: the demuxer seeks in it.
    File,
}

enum Bytes {
    Stream(Reader),
    File(File),
}

/// The bytes read, kept for a recording while one runs.
#[derive(Default)]
struct Kept {
    on: bool,
    bytes: Vec<u8>,
    /// Bytes read from the stream so far.
    seen: u64,
}

struct Tee {
    reader: Bytes,
    kept: Arc<Mutex<Kept>>,
}

impl Seek for Tee {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        match &mut self.reader {
            Bytes::File(file) => file.seek(to),
            Bytes::Stream(_) => Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "a stream")),
        }
    }
}

impl Read for Tee {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = match &mut self.reader {
            Bytes::Stream(reader) => reader.read(buffer)?,
            Bytes::File(file) => return file.read(buffer),
        };
        let mut kept = self.kept.lock().unwrap();
        if kept.on {
            kept.bytes.extend_from_slice(&buffer[..n]);
        }
        kept.seen += n as u64;
        Ok(n)
    }
}

pub(crate) struct TeleInput {
    demuxer: telecine::Demuxer<Tee>,
    /// Packets read while opening; they play first.
    pending: VecDeque<telecine::Packet>,
    /// Stream index of each track id.
    map: Vec<(u32, i32)>,
    kept: Arc<Mutex<Kept>>,
    seeking: Option<Seeking>,
}

pub(crate) enum Next {
    Packet { packet: Packet, index: i32, at: Option<f64> },
    /// A packet of a track that isn't played.
    Skip,
    Eof,
    Failed(String),
}

impl TeleInput {
    pub(crate) fn open(inner: &Inner, reader: Reader) -> Result<Self> {
        let kept = Arc::new(Mutex::new(Kept::default()));
        let clock = std::time::Instant::now();
        let demuxer = telecine::Demuxer::new(Tee { reader: Bytes::Stream(reader), kept: kept.clone() })?;
        Self::probe(inner, demuxer, kept, None, clock)
    }

    /// A file it can seek in (an MP4, read in place).
    pub(crate) fn open_file(inner: &Inner, file: File) -> Result<Self> {
        let kept = Arc::new(Mutex::new(Kept::default()));
        let clock = std::time::Instant::now();
        let demuxer = telecine::Demuxer::open(Tee { reader: Bytes::File(file), kept: kept.clone() })?;
        Self::probe(inner, demuxer, kept, Some(Seeking::File), clock)
    }

    /// Reads a few pictures ahead, for the frame rate and the start time.
    fn probe(
        inner: &Inner,
        mut demuxer: telecine::Demuxer<Tee>,
        kept: Arc<Mutex<Kept>>,
        seeking: Option<Seeking>,
        clock: std::time::Instant,
    ) -> Result<Self> {
        let mut pending = VecDeque::new();
        let has_video = demuxer.tracks().iter().any(|t| matches!(t.kind, telecine::TrackKind::Video { .. }));
        if has_video {
            let mut frames = 0;
            while frames < PROBE_FRAMES && pending.len() < PROBE_PACKETS && !inner.stopping() {
                let Some(packet) = demuxer.read()? else { break };
                if is_video(&demuxer, packet.track) {
                    frames += 1;
                }
                pending.push_back(packet);
            }
        }
        log::info!("player: telecine opened in {} ms", clock.elapsed().as_millis());
        let map = demuxer.tracks().iter().enumerate().map(|(i, t)| (t.id, i as i32)).collect();
        Ok(Self { demuxer, pending, map, kept, seeking })
    }

    /// Makes it a recording that seeks by opening `open` again.
    pub(crate) fn seekable(&mut self, open: super::demux::Seeker, duration: f64) {
        self.seeking = Some(Seeking::Playlist { open, duration });
    }

    /// Reads on from `seconds` into the input (`target` on the stream's clock), from a key frame at or before it.
    pub(crate) fn seek(&mut self, seconds: f64, target: f64) -> Result<()> {
        match &self.seeking {
            None => bail!("this stream can't seek"),
            // Segments start at key frames: the one holding the time is opened, a moment early in case the
            // playlist's lengths run a little ahead of the stream's times.
            Some(Seeking::Playlist { open, .. }) => {
                let (reader, _) = open((seconds - 0.25).max(0.0))?;
                let tee = Tee { reader: Bytes::Stream(reader), kept: self.kept.clone() };
                self.demuxer = telecine::Demuxer::new(tee)?;
            }
            Some(Seeking::File) => {
                self.demuxer.seek((target * 1e7) as i64)?;
            }
        }
        self.pending.clear();
        Ok(())
    }

    pub(crate) fn streams(&self, with_video: bool) -> Result<Streams> {
        let first = |id: u32| self.pending.iter().find(|p| p.track == id).and_then(|p| seconds(p.pts));
        let (format, duration) = match &self.seeking {
            None => ("mpegts", None),
            Some(Seeking::Playlist { duration, .. }) => ("hls", Some(*duration).filter(|d| *d > 0.0)),
            Some(Seeking::File) => ("file", self.demuxer.duration().and_then(seconds)),
        };
        let mut info = MediaInfo {
            format: format.into(),
            start: self.pending.iter().filter_map(|p| seconds(p.pts)).reduce(f64::min),
            duration,
            seekable: self.seeking.is_some(),
            ..Default::default()
        };
        let mut video = None;
        let mut audio = Vec::new();
        for (track, &(_, index)) in self.demuxer.tracks().iter().zip(&self.map) {
            match track.kind {
                telecine::TrackKind::Video { codec, width, height } if with_video && video.is_none() => {
                    let Some(name) = video_codec(codec) else { continue };
                    let frame_rate = self.frame_rate(track.id);
                    info.video = Some(VideoTrack {
                        index,
                        codec: name.into(),
                        width,
                        height,
                        frame_rate,
                        start: first(track.id),
                        pixel_aspect: None,
                    });
                    video = Some(super::demux::VideoSource {
                        index,
                        queue: Queue::new(),
                        track: track.clone(),
                        frame_rate,
                    });
                }
                telecine::TrackKind::Audio { codec, sample_rate, channels } if sample_rate > 0 => {
                    let name = match codec {
                        telecine::AudioCodec::Aac => "aac",
                        telecine::AudioCodec::Mp3 => "mp3",
                        _ => continue,
                    };
                    info.audio.push(AudioTrack {
                        index,
                        language: track.language.clone(),
                        title: None,
                        codec: name.into(),
                        channels: channels as u32,
                        sample_rate,
                        default: audio.is_empty(),
                        start: first(track.id),
                    });
                    audio.push(super::demux::AudioSource { index, queue: Queue::new(), track: track.clone(), input: 0 });
                }
                _ => {}
            }
        }
        if video.is_none() && audio.is_empty() {
            bail!("no video or audio stream");
        }
        Ok((info, video, audio))
    }

    /// The first audio stream's index.
    pub(crate) fn best_audio(&self) -> Option<i32> {
        let tracks = self.demuxer.tracks().iter().zip(&self.map);
        tracks.filter(|(t, _)| matches!(t.kind, telecine::TrackKind::Audio { .. })).map(|(_, &(_, i))| i).next()
    }

    /// The next packet. Hands what was read meanwhile to `recording`, or drops it when nothing records.
    pub(crate) fn next(&mut self, recording: Option<&crate::record::Recording>) -> Next {
        let read = match self.pending.pop_front() {
            Some(packet) => Ok(Some(packet)),
            None => self.demuxer.read(),
        };
        self.record(recording);
        let packet = match read {
            Ok(Some(packet)) => packet,
            Ok(None) => return Next::Eof,
            Err(e) => return Next::Failed(e.to_string()),
        };
        let Some(&(_, index)) = self.map.iter().find(|(id, _)| *id == packet.track) else {
            return Next::Skip;
        };
        if packet.discontinuity {
            log::info!("player: stream discontinuity");
        }
        let at = seconds(packet.dts);
        let packet = Packet {
            data: packet.data,
            pts: packet.pts,
            dts: packet.dts,
            duration: packet.duration,
            key: packet.keyframe,
            index,
        };
        Next::Packet { packet, index, at }
    }

    fn record(&self, recording: Option<&crate::record::Recording>) {
        let mut kept = self.kept.lock().unwrap();
        let recording = recording.filter(|r| r.is_recording());
        kept.on = recording.is_some();
        if kept.bytes.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut kept.bytes);
        let offset = kept.seen - bytes.len() as u64;
        drop(kept);
        if let Some(recording) = recording {
            recording.bytes(&bytes, offset);
        }
    }

    /// Frames per second from the video packets read while opening.
    fn frame_rate(&self, id: u32) -> Option<f64> {
        let mut times: Vec<i64> = self.pending.iter().filter(|p| p.track == id).map(|p| p.pts).collect();
        times.sort_unstable();
        let mut steps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0).collect();
        if steps.is_empty() {
            return None;
        }
        steps.sort_unstable();
        let rate = 1e7 / steps[steps.len() / 2] as f64;
        const KNOWN: [f64; 9] = [23.976, 24.0, 25.0, 29.97, 30.0, 48.0, 50.0, 59.94, 60.0];
        let known = KNOWN.into_iter().find(|k| (rate - k).abs() / k < 0.01);
        Some(known.unwrap_or((rate * 100.0).round() / 100.0))
    }
}

fn is_video(demuxer: &telecine::Demuxer<Tee>, id: u32) -> bool {
    demuxer.tracks().iter().any(|t| t.id == id && matches!(t.kind, telecine::TrackKind::Video { .. }))
}

fn video_codec(codec: telecine::VideoCodec) -> Option<&'static str> {
    match codec {
        telecine::VideoCodec::H264 => Some("h264"),
        telecine::VideoCodec::Hevc => Some("hevc"),
        telecine::VideoCodec::Vp9 => Some("vp9"),
        _ => None,
    }
}
