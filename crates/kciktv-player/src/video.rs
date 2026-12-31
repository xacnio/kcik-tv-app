//! Video decode thread: presents each frame when the clock reaches it, drops late ones.
//! Decoding and drawing are in `out`.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::demux::VideoSource;
use crate::packet::{seconds, Packet};
use crate::player::{Session, LEAD_LIMIT};
use crate::queue::Item;

#[cfg_attr(windows, path = "video_d3d.rs")]
#[cfg_attr(not(windows), path = "video_cpu.rs")]
mod out;
use out::Output;

/// Frames later than this are dropped.
const LATE: f64 = 0.05;
/// Show at least one frame this often, even when late.
const SHOW_EVERY: Duration = Duration::from_millis(500);
/// A PTS jump this large re-anchors the clock when audio is not driving it.
const JUMP: f64 = 2.0;
/// How long video waits for audio to set the clock.
const AUDIO_GRACE: Duration = Duration::from_secs(1);

/// telecine's decoder (H.264 / HEVC / VP9).
struct Tele {
    decoder: telecine::VideoDecoder,
    /// Parameter sets given as Annex B extradata: they go before the first access unit.
    prefix: Option<Vec<u8>>,
}

impl Tele {
    fn open(track: &telecine::Track, output: &Output) -> Result<Self> {
        let telecine::TrackKind::Video { codec, .. } = track.kind else { anyhow::bail!("not a video track") };
        let extradata = track.config.clone();
        let mut decoder = out::decoder(output, codec)?;
        let mut prefix = None;
        // avcC / hvcC (an MP4's) start with their version, 1; Annex B (a TS's, rarely given) with a start code.
        if extradata.first() == Some(&1) {
            decoder
                .configure(&extradata)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        } else if !extradata.is_empty() {
            prefix = Some(extradata);
        }
        Ok(Self { decoder, prefix })
    }

    /// One access unit, its time in 100 ns.
    fn decode(&mut self, data: &[u8], time: i64) -> Result<()> {
        let result = match self.prefix.take() {
            Some(mut first) => {
                first.extend_from_slice(data);
                self.decoder.decode(&first, time)
            }
            None => self.decoder.decode(data, time),
        };
        result.map_err(|e| anyhow::anyhow!("{e}"))
    }

    fn receive(&mut self) -> Option<telecine::DecodedFrame> {
        self.decoder.receive()
    }

    fn flush(&mut self) -> Result<()> {
        self.decoder.flush().map_err(|e| anyhow::anyhow!("{e}"))
    }

    fn reset(&mut self) {
        self.decoder.reset();
    }
}

/// The size a picture shows at: its pixel aspect applied to the width (kept even).
fn display_size(width: u32, height: u32, (num, den): (u32, u32)) -> (u32, u32) {
    if num > 0 && den > 0 && num != den {
        (((width as u64 * num as u64 / den as u64) as u32 + 1) & !1, height)
    } else {
        (width, height)
    }
}

/// telecine's decoder, and whether the stream ended (what it holds is coming out).
struct Dec {
    tele: Tele,
    draining: bool,
    /// After a decode error: packets are skipped until a key frame.
    broken: bool,
}

impl Dec {
    fn send(&mut self, session: &Session, packet: &Packet) {
        if self.broken && !packet.key {
            return;
        }
        self.broken = false;
        if let Err(e) = self.tele.decode(&packet.data, packet.pts) {
            session.inner.report(format!("video decode: {e:#}"));
            log::warn!("video decode: {e:#}");
            self.tele.reset();
            self.broken = true;
        }
    }

    fn flush(&mut self) {
        self.tele.reset();
        self.draining = false;
        self.broken = false;
    }

    /// The stream ended: what the decoder holds comes out, then `None` with `draining` set.
    fn finish(&mut self) {
        if let Err(e) = self.tele.flush() {
            log::warn!("video flush: {e:#}");
        }
        self.draining = true;
    }
}

/// The output and its decoder: made while the picture is wanted, let go while it is not.
fn open_video(source: &VideoSource) -> Result<(Output, Dec)> {
    let output = Output::new()?;
    let tele = Tele::open(&source.track, &output)?;
    Ok((output, Dec { tele, draining: false, broken: false }))
}

pub(crate) fn run(session: &Session, source: &VideoSource) -> Result<()> {
    let inner = session.inner;
    let shared = &inner.shared;
    let mut video = inner.picture.load(Ordering::SeqCst).then(|| open_video(source)).transpose()?;
    let frame_time = source.frame_rate.map_or(0.04, |r| 1.0 / r);

    let mut serial = inner.serial.load(Ordering::SeqCst);
    let mut target: Option<f64> = None;
    let mut first = true;
    let mut ended = false;
    let mut last_shown = Instant::now();
    let mut unanchored: Option<Instant> = None;

    while !session.quit() {
        let wanted = inner.picture.load(Ordering::SeqCst);
        if wanted != video.is_some() {
            if wanted {
                // Back from the newest key frame the clock reached, decoded up to the clock (frames before it
                // skipped), so the picture shows at once and in step with the sound.
                let (output, mut dec) = open_video(source)?;
                dec.broken = true;
                video = Some((output, dec));
                first = true;
                ended = false;
                unanchored = None;
                if let Some(now) = inner.clock.get() {
                    target = Some(target.map_or(now, |t| t.max(now)));
                }
            } else {
                // Sound only: the decoder, its device and the shared surface go (the UI stops drawing it).
                video = None;
                *shared.surface.lock().unwrap() = None;
                inner.picture_counts.store(false, Ordering::SeqCst);
                log::debug!("video: picture off, decoder let go");
            }
        }
        let Some((output, dec)) = video.as_mut() else {
            // No picture: packets pass undecoded as the clock reaches them (from the newest key frame it reached
            // the picture can start again), following seeks and the end so the session stays in step.
            match source.queue.skip_passed(inner.clock.get()) {
                None => {
                    std::thread::sleep(Duration::from_millis(40));
                    session.evaluate();
                }
                Some(Item::Packet(_)) => {}
                Some(Item::Flush { serial: next, target: wanted }) => {
                    serial = next;
                    target = wanted;
                    first = true;
                    ended = false;
                    session.video_done.store(false, Ordering::SeqCst);
                }
                Some(Item::Eof) => {
                    ended = true;
                    session.video_done.store(true, Ordering::SeqCst);
                    session.evaluate();
                }
            }
            continue;
        };
        if !ended {
            match dec.tele.receive() {
                None if dec.draining => {
                    ended = true;
                    session.video_done.store(true, Ordering::SeqCst);
                    session.evaluate();
                }
                None => {}
                Some(picture) => {
                    let (width, height) = (picture.width, picture.height);
                    let pts = seconds(picture.time);
                    let skip = inner.serial.load(Ordering::SeqCst) != serial
                        || matches!((target, pts), (Some(t), Some(p)) if p < t - frame_time / 2.0);
                    if !skip {
                        target = None;
                        if let Some(due) =
                            wait(session, pts, serial, first, last_shown, &mut unanchored)
                        {
                            match out::show_tele(output, &picture) {
                                Ok(info) => {
                                    if info.is_some() {
                                        *shared.surface.lock().unwrap() = info;
                                    }
                                    shared.frames.fetch_add(1, Ordering::Relaxed);
                                    shared.hardware.store(out::hardware(&dec.tele.decoder), Ordering::Relaxed);
                                    if let Some(early) = due {
                                        shared
                                            .drift_us
                                            .store((early * 1e6) as i64, Ordering::Relaxed);
                                    }
                                }
                                Err(e) => inner.report(format!("video: {e:#}")),
                            }
                            if first {
                                // A short probe may not have seen the picture's size; the first frame has it.
                                let mut info = shared.info.lock().unwrap();
                                if let Some(video) = info
                                    .as_mut()
                                    .and_then(|i| i.video.as_mut())
                                    .filter(|v| v.width == 0)
                                {
                                    (video.width, video.height) = (width, height);
                                }
                                drop(info);
                                inner.emit(crate::Event::FirstPicture);
                                // The picture is back: its queue counts toward buffering again.
                                if inner.picture.load(Ordering::SeqCst) {
                                    inner.picture_counts.store(true, Ordering::SeqCst);
                                }
                            }
                            first = false;
                            last_shown = Instant::now();
                            session.video_primed.store(true, Ordering::SeqCst);
                        } else if inner.serial.load(Ordering::SeqCst) == serial {
                            shared.dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    continue;
                }
            }
        }
        match source.queue.pop(Duration::from_millis(20)) {
            None => session.evaluate(),
            Some(Item::Packet(packet)) => dec.send(session, &packet),
            Some(Item::Flush {
                serial: next,
                target: wanted,
            }) => {
                dec.flush();
                serial = next;
                target = wanted;
                first = true;
                ended = false;
                unanchored = None;
                session.video_done.store(false, Ordering::SeqCst);
                session.video_primed.store(false, Ordering::SeqCst);
            }
            Some(Item::Eof) => dec.finish(),
        }
    }
    Ok(())
}

/// Waits until a frame is due. `Some(early)` shows it (offset to the clock, if known); `None` drops it.
fn wait(
    session: &Session,
    pts: Option<f64>,
    serial: u64,
    first: bool,
    last_shown: Instant,
    unanchored: &mut Option<Instant>,
) -> Option<Option<f64>> {
    let inner = session.inner;
    let clock = &inner.clock;
    let Some(pts) = pts else {
        return Some(None);
    };
    // Show the first frame after open or seek immediately.
    if first {
        if !session.audio_drives() && clock.get().is_none() {
            clock.set(pts, serial, false);
        }
        return Some(None);
    }
    loop {
        if session.quit() || inner.serial.load(Ordering::SeqCst) != serial {
            return None;
        }
        let Some(now) = clock.get() else {
            // Audio sets the clock; video sets it when there is no audio or audio is too slow to start.
            let since = *unanchored.get_or_insert_with(Instant::now);
            if !session.audio_drives() || (clock.running() && since.elapsed() > AUDIO_GRACE) {
                clock.set(pts, serial, false);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
            continue;
        };
        let mut early = pts - now;
        if early.abs() > JUMP && !clock.mastered(Duration::from_secs(1)) {
            clock.set(pts, serial, false);
            early = 0.0;
        }
        if early > LEAD_LIMIT {
            return Some(Some(early));
        }
        if early > 0.001 {
            std::thread::sleep(Duration::from_secs_f64(early.min(0.01)));
            continue;
        }
        if early < -LATE && last_shown.elapsed() < SHOW_EVERY {
            return None;
        }
        return Some(Some(early));
    }
}
