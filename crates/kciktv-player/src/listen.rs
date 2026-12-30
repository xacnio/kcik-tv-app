//! Speech for captions: the playing audio stream's packets, decoded again on a thread of their own as the
//! demuxer reads them (ahead of the speakers by what the input has buffered), handed to a [`Listener`] as
//! 16 kHz mono with the input time they start at. Captions made from them can then be timed to the picture.

use std::time::Duration;

use crate::packet::seconds;
use crate::player::Session;
use crate::queue::Item;

/// The rate a [`Listener`] hears at.
pub const LISTEN_RATE: u32 = 16_000;

/// Hears the playing audio (see the module).
pub trait Listener: Send + Sync {
    /// `samples` (mono, [`LISTEN_RATE`]) starting `start` seconds into the input (the time a cue has).
    fn heard(&self, start: f64, samples: &[f32]);
    /// The input jumped (a seek, another audio track): what comes next doesn't follow what was heard.
    fn reset(&self);
}

/// Decodes the listened copy of the playing audio until the session ends.
pub(crate) fn run(session: &Session) {
    let inner = session.inner;
    let start = session.info.start.unwrap_or(0.0);
    // The track listened to and its decoder (telecine's, giving 16 kHz mono itself).
    let mut open: Option<(i32, telecine::AudioDecoder)> = None;
    // The input time the next samples start at (when a frame has none).
    let mut next: Option<f64> = None;
    while !session.quit() {
        let item = session.listen_queue.pop(Duration::from_millis(50));
        let listener = inner.shared.listener.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(listener) = listener else {
            open = None;
            continue;
        };
        let packet = match item {
            None | Some(Item::Eof) => continue,
            Some(Item::Flush { .. }) => {
                if let Some((_, decoder)) = open.as_mut() {
                    decoder.reset();
                }
                next = None;
                listener.reset();
                continue;
            }
            Some(Item::Packet(packet)) => packet,
        };
        if open.as_ref().map(|(index, _)| *index) != Some(packet.index) {
            // Another audio track: a decoder for it, and the listener starts over.
            open = None;
            next = None;
            listener.reset();
            // (The demuxer numbers the listened packets as its audio sources are.)
            let Some(source) = session.audio_source(packet.index) else {
                continue;
            };
            match telecine::AudioDecoder::for_track(&source.track, Some((LISTEN_RATE, 1))) {
                Ok(decoder) => open = Some((packet.index, decoder)),
                Err(e) => {
                    inner.report(format!("captions audio: {e}"));
                    continue;
                }
            }
        }
        let Some((_, decoder)) = open.as_mut() else { continue };
        if let Err(e) = decoder.decode(&packet.data, packet.pts) {
            log::debug!("captions audio: {e}");
        }
        while let Some(heard) = decoder.receive() {
            let pts = seconds(heard.time).map(|p| p - start);
            if !heard.samples.is_empty() {
                let at = pts.or(next).unwrap_or(0.0);
                next = Some(at + heard.samples.len() as f64 / LISTEN_RATE as f64);
                listener.heard(at, &heard.samples);
            }
        }
    }
}
