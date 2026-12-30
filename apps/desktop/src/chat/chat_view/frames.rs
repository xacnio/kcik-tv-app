//! Animated emotes moved by the chat's own clock: GPUI redraws a view whenever an animated picture's next frame
//! is due, so out-of-step GIFs redraw the panel every refresh. Here each emote is decoded once off the UI thread
//! into per-frame pictures, and the chat picks the frame for its clock's time.

use gpui::{App, Image, RenderImage};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

/// The clock's period without a frame-rate setting (~20 fps), and the most while the chat is busy.
pub(crate) const TICK: Duration = Duration::from_millis(50);
pub(crate) const TICK_BUSY: Duration = Duration::from_millis(90);

/// The clock's period for at most `fps` frames a second (15, 30 or 60), slowed to [`TICK_BUSY`] while the chat is busy.
pub(crate) fn tick(fps: u32, busy: bool) -> Duration {
    let tick = if fps == 0 {
        TICK
    } else {
        Duration::from_millis(1000 / u64::from(fps.min(120)))
    };
    if busy { tick.max(TICK_BUSY) } else { tick }
}

/// An emote's frames, each with the time (ms into the loop) it ends at.
pub(crate) struct Frames {
    frames: Vec<(Arc<RenderImage>, u64)>,
    total_ms: u64,
}

impl Frames {
    pub(crate) fn moves(&self) -> bool {
        self.frames.len() > 1
    }

    /// The memory its pixels take (each frame is also a texture of the same size on the GPU).
    fn bytes(&self) -> usize {
        self.frames
            .iter()
            .map(|(f, _)| {
                let size = f.size(0);
                size.width.0 as usize * size.height.0 as usize * 4
            })
            .sum()
    }

    /// The frame shown `ms` into the chat's clock.
    pub(crate) fn at(&self, ms: u64) -> Arc<RenderImage> {
        if !self.moves() || self.total_ms == 0 {
            return self.frames[0].0.clone();
        }
        let t = ms % self.total_ms;
        let ix = self
            .frames
            .partition_point(|(_, end)| *end <= t)
            .min(self.frames.len() - 1);
        self.frames[ix].0.clone()
    }
}

enum Slot {
    Loading,
    /// `used`: when something last asked for them (every frame they are drawn).
    Ready(Arc<Frames>, std::time::Instant),
    Failed,
}

/// Where an emote's frames are.
pub(crate) enum Got {
    Ready(Arc<Frames>),
    Pending,
    /// Not decodable here: drawn by GPUI as it is.
    Failed,
}

static CACHE: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);

/// Splits a decoded picture into one per frame; frames under 20 ms show for 100 ms, as in browsers.
fn split(decoded: &RenderImage, side: u32) -> Option<Frames> {
    let count = decoded.frame_count();
    if count == 0 {
        return None;
    }
    let mut frames = Vec::with_capacity(count);
    let mut end = 0u64;
    for ix in 0..count {
        let size = decoded.size(ix);
        let bytes = decoded.as_bytes(ix)?.to_vec();
        let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)?;
        let buffer = shrink(buffer, side);
        let (num, den) = decoded.delay(ix).numer_denom_ms();
        let ms = if den == 0 { 0 } else { (num / den) as u64 };
        end += if ms < 20 { 100 } else { ms };
        let frame = image::Frame::from_parts(buffer, 0, 0, image::Delay::from_numer_denom_ms(0, 1));
        frames.push((Arc::new(RenderImage::new(vec![frame])), end));
    }
    Some(Frames {
        frames,
        total_ms: end,
    })
}

/// An animated WebP's frames (BGRA); `None` for anything else. GPUI reads only a WebP's first frame.
fn animated_webp(image: &Image, side: u32) -> Option<Frames> {
    use image::AnimationDecoder as _;
    if image.format != gpui::ImageFormat::Webp {
        return None;
    }
    let decoder =
        image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&image.bytes[..])).ok()?;
    if !decoder.has_animation() {
        return None;
    }
    let mut frames = Vec::new();
    let mut end = 0u64;
    for frame in decoder.into_frames() {
        let frame = frame.ok()?;
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = if den == 0 { 0 } else { (num / den) as u64 };
        end += if ms < 20 { 100 } else { ms };
        // Blerp's are full-size clips (hundreds of frames): kept at what a tile shows, not in GBs of RAM.
        let mut buffer = shrink(frame.into_buffer(), side);
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        let frame = image::Frame::from_parts(buffer, 0, 0, image::Delay::from_numer_denom_ms(0, 1));
        frames.push((Arc::new(RenderImage::new(vec![frame])), end));
    }
    if frames.len() < 2 {
        return None;
    }
    Some(Frames {
        frames,
        total_ms: end,
    })
}

/// A frame shrunk to `side` (drawn much smaller than it is, the GPU would leave it jagged).
fn shrink(buffer: image::RgbaImage, side: u32) -> image::RgbaImage {
    crate::ui::images::shrink_rgba(&buffer, side, image::imageops::FilterType::CatmullRom)
        .unwrap_or(buffer)
}

/// What the decoded frames take, all told (the memory report).
pub(crate) fn total_bytes() -> usize {
    CACHE
        .lock()
        .unwrap()
        .values()
        .map(|slot| match slot {
            Slot::Ready(frames, _) => frames.bytes(),
            _ => 0,
        })
        .sum()
}

/// The cache's key: a picture's frames at one size.
fn key(url: &str, side: u32) -> String {
    format!("{url}#{side}")
}

/// The frames of the picture at `url`, at `side`, if they are decoded already (nothing is started).
pub(crate) fn peek(url: &str, side: u32) -> Option<Arc<Frames>> {
    match CACHE.lock().unwrap().get_mut(&key(url, side)) {
        Some(Slot::Ready(frames, used)) => {
            *used = std::time::Instant::now();
            Some(frames.clone())
        }
        _ => None,
    }
}

/// An emote not drawn for this long gives its frames and textures back (a busy chat goes through hundreds).
const IDLE: Duration = Duration::from_secs(20);
/// Past this much, the emotes drawn longest ago go first (whatever their idle time; what's on screen stays).
const CAP_BYTES: usize = 24 << 20;

/// Lets go of the emotes nothing has drawn since `mark` (see [`crate::ui::images::sweep`]) and for [`IDLE`] before it.
pub(crate) fn sweep(mark: std::time::Instant, cx: &mut App) -> usize {
    sweep_idle(mark, IDLE, cx)
}

/// Every emote not on screen lets go of its frames at once (the window is out of sight).
pub(crate) fn release_all(cx: &mut App) -> usize {
    sweep_idle(std::time::Instant::now(), Duration::ZERO, cx)
}

fn sweep_idle(mark: std::time::Instant, idle: Duration, cx: &mut App) -> usize {
    let now = std::time::Instant::now();
    let mut gone = Vec::new();
    let mut cache = CACHE.lock().unwrap();
    cache.retain(|_, slot| match slot {
        Slot::Ready(frames, used)
            if *used < mark
                && now.saturating_duration_since(*used) >= idle
                && Arc::strong_count(frames) == 1 =>
        {
            gone.push(frames.clone());
            false
        }
        _ => true,
    });
    // Still too much: the least lately drawn of those off screen go too.
    let mut total: usize = cache
        .values()
        .map(|slot| match slot {
            Slot::Ready(frames, _) => frames.bytes(),
            _ => 0,
        })
        .sum();
    if total > CAP_BYTES {
        let mut idle: Vec<(std::time::Instant, String, usize)> = cache
            .iter()
            .filter_map(|(key, slot)| match slot {
                Slot::Ready(frames, used) if *used < mark && Arc::strong_count(frames) == 1 => {
                    Some((*used, key.clone(), frames.bytes()))
                }
                _ => None,
            })
            .collect();
        idle.sort_by_key(|(used, _, _)| *used);
        for (_, key, bytes) in idle {
            if total <= CAP_BYTES {
                break;
            }
            if let Some(Slot::Ready(frames, _)) = cache.remove(&key) {
                gone.push(frames);
                total -= bytes;
            }
        }
    }
    drop(cache);
    let count = gone.len();
    for frames in gone {
        for (frame, _) in &frames.frames {
            cx.drop_image(frame.clone(), None);
        }
    }
    count
}

/// The frames of the picture at `url` once decoded; until then starts decoding and calls `done` when finished.
pub(crate) fn get(
    url: &str,
    image: &Arc<Image>,
    side: u32,
    cx: &mut App,
    done: impl FnOnce(&mut App) + 'static,
) -> Got {
    {
        let mut cache = CACHE.lock().unwrap();
        match cache.get_mut(&key(url, side)) {
            Some(Slot::Ready(frames, used)) => {
                *used = std::time::Instant::now();
                return Got::Ready(frames.clone());
            }
            Some(Slot::Loading) => return Got::Pending,
            Some(Slot::Failed) => return Got::Failed,
            None => {
                cache.insert(key(url, side), Slot::Loading);
            }
        }
    }
    let url = key(url, side);
    let image = image.clone();
    let svg = cx.svg_renderer();
    let decode = cx.background_executor().spawn(async move {
        animated_webp(&image, side)
            .or_else(|| image.to_image_data(svg).ok().and_then(|d| split(&d, side)))
    });
    cx.spawn(async move |cx| {
        let slot = match decode.await {
            Some(frames) => Slot::Ready(Arc::new(frames), std::time::Instant::now()),
            None => {
                log::warn!("frames: could not decode {url}");
                Slot::Failed
            }
        };
        CACHE.lock().unwrap().insert(url, slot);
        let _ = cx.update(done);
    })
    .detach();
    Got::Pending
}
