//! A short video decoded whole into small pictures, for a looping animation drawn by the UI (Kick's profile
//! themes: four seconds of VP9). Not for playback: no sound, no clock, every frame kept in memory.
//! telecine reads it from memory (WebM demux, VP9 / H.264 / HEVC on the GPU, or off Windows the CPU where the GPU
//! has no decoder, scaled to BGRA).

use anyhow::{bail, Context, Result};

/// The pictures of a clip, BGRA rows packed `width * 4` bytes apart.
pub struct Clip {
    pub width: u32,
    pub height: u32,
    /// How long each kept picture shows.
    pub frame_ms: u32,
    pub frames: Vec<Vec<u8>>,
}

/// Decodes the video in `bytes` (WebM, Matroska, MP4 or MPEG-TS), `width` pixels wide (never wider than it is),
/// keeping every `step`th picture and at most `max_frames`.
pub fn decode_clip_bytes(bytes: &[u8], width: u32, step: usize, max_frames: usize) -> Result<Clip> {
    let step = step.max(1);
    let mut demuxer = telecine::Demuxer::new(std::io::Cursor::new(bytes))?;
    let (id, codec, src_w, src_h) = demuxer
        .tracks()
        .iter()
        .find_map(|t| match t.kind {
            telecine::TrackKind::Video { codec, width, height } => Some((t.id, codec, width, height)),
            _ => None,
        })
        .context("no video")?;
    let config = demuxer.tracks().iter().find(|t| t.id == id).map(|t| t.config.clone()).unwrap_or_default();
    #[cfg(windows)]
    let (_d3d, mut decoder) = {
        use windows::core::Interface;
        let d3d = crate::d3d::Device::create()?;
        let raw = d3d.device.as_raw();
        let device = unsafe {
            <windows_telecine::Win32::Graphics::Direct3D11::ID3D11Device as windows_telecine::core::Interface>::from_raw_borrowed(&raw)
        }
        .context("device")?;
        let decoder = telecine::VideoDecoder::new(device, codec)?;
        (d3d, decoder)
    };
    #[cfg(not(windows))]
    let mut decoder = telecine::VideoDecoder::new(codec)?;
    if config.first() == Some(&1) {
        decoder.configure(&config)?;
    }
    let mut reader = telecine::FrameReader::new();
    let (src_w, src_h) = (src_w.max(1), src_h.max(1));
    let width = width.clamp(1, src_w);
    let height = ((width as f64 * src_h as f64 / src_w as f64).round() as u32).max(1);
    let mut frames = Vec::new();
    let mut times = Vec::new();
    let mut seen = 0usize;
    let mut take = |decoder: &mut telecine::VideoDecoder, frames: &mut Vec<Vec<u8>>| -> Result<bool> {
        while let Some(frame) = decoder.receive() {
            let keep = seen.is_multiple_of(step);
            seen += 1;
            if keep {
                frames.push(reader.bgra(&frame, width, height)?.to_vec());
                if frames.len() >= max_frames {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    };
    let mut full = false;
    while let Some(packet) = demuxer.read()? {
        if packet.track != id {
            continue;
        }
        times.push(packet.pts);
        decoder.decode(&packet.data, packet.pts)?;
        if take(&mut decoder, &mut frames)? {
            full = true;
            break;
        }
    }
    if !full {
        decoder.flush()?;
        take(&mut decoder, &mut frames)?;
    }
    if frames.is_empty() {
        bail!("no pictures");
    }
    // A picture's length: the commonest step between the times (100 ns), 24 fps when there is none.
    times.sort_unstable();
    let mut steps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0).collect();
    steps.sort_unstable();
    let frame_100ns = steps.get(steps.len() / 2).copied().unwrap_or(10_000_000 / 24);
    let frame_ms = (frame_100ns as f64 * step as f64 / 10_000.0).round() as u32;
    Ok(Clip { width, height, frame_ms, frames })
}
