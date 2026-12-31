//! Remote pictures fetched once through the core HTTP client and drawn by GPUI from their bytes.
//! Pictures not shown for a while are released by [`sweep`]: decoded frames first, later the bytes.

use gpui::{App, Image, ImageFormat};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

enum Slot {
    Loading,
    /// `used`: when something last asked for it (every frame it is drawn).
    Ready(Arc<Image>, Instant),
    /// Not a picture, or gone (4xx other than 429): never retried.
    Broken,
    /// Rate limited, server or network error: retried after `retry_at` while something still shows it.
    Failed {
        tries: u32,
        retry_at: Instant,
    },
}

/// Retry wait after `tries` transient failures: 2 s doubling up to 30 s. Never given up: web.kick.com's bot
/// check refuses pictures for a while (429), then lets them through.
fn backoff(tries: u32) -> Duration {
    Duration::from_secs((2u64 << tries.min(4)).min(30))
}

/// Concurrent web.kick.com picture requests: a page of them in one burst trips its bot check.
static WEB_TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(6);
/// Minimum spacing between web.kick.com picture requests, so fast scrolling isn't one burst.
const WEB_PACE: Duration = Duration::from_millis(30);

/// Shared gate for web.kick.com pictures: one 429 pauses them all (1 s doubling up to 16 s) instead of each
/// retrying into the same refusal.
struct WebGate {
    /// When the next picture may set out.
    next: Instant,
    /// Refusals in a row; reset by the first picture let through.
    strikes: u32,
}

static WEB_GATE: LazyLock<Mutex<WebGate>> = LazyLock::new(|| {
    Mutex::new(WebGate {
        next: Instant::now(),
        strikes: 0,
    })
});

async fn web_turn() {
    loop {
        let wait = {
            let mut gate = WEB_GATE.lock().unwrap();
            let now = Instant::now();
            if gate.next <= now {
                gate.next = now + WEB_PACE;
                return;
            }
            gate.next - now
        };
        tokio::time::sleep(wait).await;
    }
}

/// A refusal pauses every web.kick.com picture; anything else lifts the pause.
fn web_answered(refused: bool) {
    let mut gate = WEB_GATE.lock().unwrap();
    if refused {
        let pause = Duration::from_secs(1 << gate.strikes.min(4));
        gate.strikes += 1;
        gate.next = gate.next.max(Instant::now() + pause);
    } else {
        gate.strikes = 0;
    }
}

static CACHE: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);
/// Each arrived picture's pixel size (from its header), for boxes that keep its shape.
static SIZES: LazyLock<Mutex<HashMap<String, (u32, u32)>>> = LazyLock::new(Default::default);

/// The pixel size of the picture at `url`, once it arrived and its header could be read.
pub fn size(url: &str) -> Option<(u32, u32)> {
    SIZES.lock().unwrap().get(url).copied()
}

/// Width and height from a picture's header, without decoding.
fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
        .filter(|(w, h)| *w > 0 && *h > 0)
}

fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") => Some(ImageFormat::Svg),
        _ => None,
    }
}

/// Most bytes a picture may be (decoded body); past it the picture is broken.
const MAX_PICTURE_BYTES: usize = 8 * 1024 * 1024;
/// Largest side handed to GPUI: it decodes every frame to full-size RGBA.
const MAX_SIDE: u32 = 4096;
/// Most pixels over a GIF's frames (frames × canvas): GPUI keeps them all decoded (64 M px is 256 MB).
const MAX_GIF_PIXELS: u64 = 64 * 1024 * 1024;
/// Most pixels over an animated WebP's frames: [`frames`](crate::chat::chat_view::frames) shrinks each as it
/// decodes and GPUI only decodes the first, so this bounds decoding time rather than memory.
const MAX_WEBP_PIXELS: u64 = 256 * 1024 * 1024;

/// Hosts whose SVGs are drawn: Kick's own and Blerp's CDN (streak art, badges, extension icons).
fn svg_host_ok(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some_and(|h| {
                h == "kick.com" || h.ends_with(".kick.com") || h == "cdn.blerp.com"
            })
    })
}

/// An SVG with nothing pointing outside it. GPUI's usvg reads `<image href>` from disk or a UNC path (Windows
/// would send the user's NTLM hash to that host), so anything that may reference elsewhere is refused.
fn svg_self_contained(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let lower = text.to_ascii_lowercase();
    const REFUSED: [&str; 6] = [
        "<image",
        "<feimage",
        "<!entity",
        "<foreignobject",
        "@import",
        "<script",
    ];
    if REFUSED.iter().any(|t| lower.contains(t)) {
        return false;
    }
    // `href=`, `xlink:href=`, any prefix's `:href=` and `url(` must name something in the file (`#id`).
    let points_inside = |marker: &str, needs_eq: bool| {
        let b = lower.as_bytes();
        let skip_ws = |i: &mut usize| {
            while *i < b.len() && b[*i].is_ascii_whitespace() {
                *i += 1;
            }
        };
        let mut from = 0;
        while let Some(at) = lower[from..].find(marker) {
            let mut i = from + at + marker.len();
            from = i;
            if needs_eq {
                skip_ws(&mut i);
                if b.get(i) != Some(&b'=') {
                    continue;
                }
                i += 1;
            }
            skip_ws(&mut i);
            if matches!(b.get(i), Some(b'"' | b'\'')) {
                i += 1;
                skip_ws(&mut i);
            }
            if b.get(i) != Some(&b'#') {
                return false;
            }
        }
        true
    };
    points_inside("href", true) && points_inside("url(", false)
}

/// The size an SVG draws at (GPUI renders remote ones at scale 1), read without resolving any reference.
fn svg_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let size = usvg::Tree::from_data(bytes, &options).ok()?.size();
    Some((size.width(), size.height()))
}

/// Width and height from a BMP header (the `image` build here has no BMP decoder).
fn bmp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let w = i32::from_le_bytes(bytes.get(18..22)?.try_into().ok()?);
    let h = i32::from_le_bytes(bytes.get(22..26)?.try_into().ok()?);
    Some((w.unsigned_abs(), h.unsigned_abs())).filter(|(w, h)| *w > 0 && *h > 0)
}

/// The pixels a GIF decodes to (each frame a full canvas, or its own size if larger), found by walking its
/// blocks without decoding; `None` when over [`MAX_GIF_PIXELS`] or a frame is over [`MAX_SIDE`].
fn gif_pixels(bytes: &[u8]) -> Option<u64> {
    let le = |i: usize| -> Option<u32> {
        Some(u16::from_le_bytes([*bytes.get(i)?, *bytes.get(i + 1)?]) as u32)
    };
    let canvas = le(6)? as u64 * le(8)? as u64;
    let table = |packed: u8| {
        if packed & 0x80 != 0 {
            3usize << ((packed & 7) + 1)
        } else {
            0
        }
    };
    let sub_blocks = |mut i: usize| -> Option<usize> {
        loop {
            let len = *bytes.get(i)? as usize;
            i += 1 + len;
            if len == 0 {
                return Some(i);
            }
        }
    };
    let mut i = 13 + table(*bytes.get(10)?);
    let mut total = 0u64;
    loop {
        match bytes.get(i) {
            // The trailer, a file cut short or junk: the decoder stops there too.
            Some(0x21) => i = sub_blocks(i + 2)?,
            Some(0x2c) => {
                let (w, h) = (le(i + 5)?, le(i + 7)?);
                if w > MAX_SIDE || h > MAX_SIDE {
                    return None;
                }
                total += canvas.max(w as u64 * h as u64);
                if total > MAX_GIF_PIXELS {
                    return None;
                }
                i += 10 + table(*bytes.get(i + 9)?);
                // The LZW code size, then the data.
                i = sub_blocks(i + 1)?;
            }
            _ => return Some(total),
        }
    }
}

/// An animated WebP's frame count (`ANMF` chunks); 1 for a still one.
fn webp_frames(bytes: &[u8]) -> u64 {
    let mut frames = 0u64;
    let mut i = 12usize;
    while let (Some(fourcc), Some(len)) = (bytes.get(i..i + 4), bytes.get(i + 4..i + 8)) {
        if fourcc == b"ANMF" {
            frames += 1;
        }
        let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
        i = i.saturating_add(8).saturating_add(len).saturating_add(len & 1);
    }
    frames.max(1)
}

/// The format to hand GPUI the picture as, if it is safe to: a known format, not too large in pixels or
/// frames, and SVG only from [`svg_host_ok`] hosts (never `untrusted`) and [`svg_self_contained`].
fn accept(url: &str, bytes: &[u8], untrusted: bool) -> Option<ImageFormat> {
    let format = format_of(bytes)?;
    let fits = |(w, h): (u32, u32)| w <= MAX_SIDE && h <= MAX_SIDE;
    let ok = match format {
        ImageFormat::Svg => {
            !untrusted
                && svg_host_ok(url)
                && svg_self_contained(bytes)
                && svg_size(bytes).is_some_and(|(w, h)| {
                    w.is_finite() && h.is_finite() && w <= MAX_SIDE as f32 && h <= MAX_SIDE as f32
                })
        }
        ImageFormat::Bmp => bmp_dimensions(bytes).is_some_and(fits),
        ImageFormat::Gif => dimensions(bytes).is_some_and(fits) && gif_pixels(bytes).is_some(),
        ImageFormat::Webp => dimensions(bytes).is_some_and(|(w, h)| {
            fits((w, h)) && webp_frames(bytes) * w as u64 * h as u64 <= MAX_WEBP_PIXELS
        }),
        _ => dimensions(bytes).is_some_and(fits),
    };
    if !ok {
        log::info!("images: refused a {format:?} picture ({} bytes)", bytes.len());
    }
    ok.then_some(format)
}

/// The picture at `url` if it has arrived; otherwise starts fetching it and redraws when it comes.
pub fn get(url: &str, cx: &mut App) -> Option<Arc<Image>> {
    get_with(url, false, false, cx)
}

/// [`get`] backed by a disk cache across runs (chat senders' pictures).
pub fn get_kept(url: &str, cx: &mut App) -> Option<Arc<Image>> {
    get_with(url, true, false, cx)
}

/// [`get`] for a picture a stranger chose (a linked page's preview and icon): public addresses only, no SVG.
pub fn get_untrusted(url: &str, cx: &mut App) -> Option<Arc<Image>> {
    get_with(url, false, true, cx)
}

fn get_with(url: &str, keep: bool, untrusted: bool, cx: &mut App) -> Option<Arc<Image>> {
    if url.is_empty() {
        return None;
    }
    // Kept apart from the same address fetched the trusted way.
    let key = if untrusted {
        format!("{url}#untrusted")
    } else {
        url.to_string()
    };
    {
        let mut cache = CACHE.lock().unwrap();
        let tries = match cache.get_mut(&key) {
            Some(Slot::Ready(image, used)) => {
                *used = Instant::now();
                return Some(image.clone());
            }
            Some(Slot::Loading | Slot::Broken) => return None,
            Some(Slot::Failed { retry_at, .. }) if Instant::now() < *retry_at => return None,
            Some(Slot::Failed { tries, .. }) => *tries,
            None => 0,
        };
        cache.insert(key.clone(), Slot::Loading);
        drop(cache);
        return fetch(url, key, tries, keep, untrusted, cx);
    }
}

/// The picture at `url` if it has arrived, without requesting it otherwise.
pub fn ready(url: &str) -> Option<Arc<Image>> {
    match CACHE.lock().unwrap().get_mut(url) {
        Some(Slot::Ready(image, used)) => {
            *used = Instant::now();
            Some(image.clone())
        }
        _ => None,
    }
}

const SWEEP_EVERY: Duration = Duration::from_secs(30);

/// Runs [`sweep`] periodically, redrawing every window first so what's on screen is marked as used.
pub fn start_sweeper(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SWEEP_EVERY).await;
            let mark = Instant::now();
            if cx.update(|cx| cx.refresh_windows()).is_err() {
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let swept = cx.update(|cx| {
                let (undecoded, forgotten) = sweep(mark, cx);
                let emotes = crate::chat::chat_view::frames::sweep(mark, cx);
                log::info!("{}", report(cx));
                if undecoded + forgotten + emotes > 0 {
                    log::debug!(
                        "memory: {undecoded} pictures undecoded, {forgotten} forgotten, {emotes} animated emotes let go"
                    );
                    // Return freed memory (and decoding peaks) to the OS instead of keeping it in the heap.
                    crate::system::background::give_back_heap();
                }
            });
            if swept.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Process memory and picture cache sizes, for the log.
fn report(cx: &App) -> String {
    let mut bytes = 0usize;
    let (mut ready, mut small, mut decoded, mut decoded_bytes, mut moving) = (0, 0, 0, 0usize, 0);
    let mut biggest: Vec<(usize, String)> = Vec::new();
    let (mut loading, mut failed, mut broken) = (0, 0, 0);
    for (url, slot) in CACHE.lock().unwrap().iter() {
        let image = match slot {
            Slot::Ready(image, _) => image,
            Slot::Loading => {
                loading += 1;
                continue;
            }
            Slot::Failed { .. } => {
                failed += 1;
                continue;
            }
            Slot::Broken => {
                broken += 1;
                continue;
            }
        };
        ready += 1;
        bytes += image.bytes.len();
        if url.contains("#small") {
            small += 1;
        }
        if let Some(render) = image.loaded_render_image(cx) {
            decoded += 1;
            let frames = render.frame_count();
            if frames > 1 {
                moving += 1;
            }
            let size: usize = (0..frames)
                .map(|i| {
                    let s = render.size(i);
                    s.width.0 as usize * s.height.0 as usize * 4
                })
                .sum();
            decoded_bytes += size;
            biggest.push((size, url.clone()));
        }
    }
    biggest.sort_by(|a, b| b.0.cmp(&a.0));
    let top: Vec<String> = biggest
        .iter()
        .take(3)
        .map(|(size, url)| {
            let short = url.rsplit('/').next().unwrap_or(url);
            format!(
                "{} KB {}",
                size / 1024,
                short.chars().take(40).collect::<String>()
            )
        })
        .collect();
    let (own, second, second_name) = process_memory();
    format!(
        "memory: process {own} MB ({second_name} {second} MB); pictures {ready} ({small} shrunk; {loading} loading, {failed} failed, {broken} broken) {} MB bytes, {decoded} decoded ({moving} moving) {} MB; emote frames {} MB; biggest: {}",
        bytes >> 20,
        decoded_bytes >> 20,
        crate::chat::chat_view::frames::total_bytes() >> 20,
        top.join(", ")
    )
}

/// The process's memory in MB as the system's monitor shows it, then a second figure and its name. Windows: the
/// private working set (Task Manager) and the commit. Linux: the private resident memory and all of it resident.
/// macOS: the footprint (Activity Monitor) and the resident memory.
fn process_memory() -> (usize, usize, &'static str) {
    #[cfg(windows)]
    // SAFETY: the counters struct is plain data sized for the call; the handle is the current process's.
    unsafe {
        use windows::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
        };
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        )
        .is_ok()
        {
            return (c.PrivateWorkingSetSize >> 20, c.PrivateUsage >> 20, "commit");
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        // Lines like `RssAnon:   123456 kB`.
        let field = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
                .and_then(|v| v.trim().strip_suffix("kB")?.trim().parse::<usize>().ok())
                .unwrap_or(0)
        };
        return (field("RssAnon") >> 10, field("VmRSS") >> 10, "resident");
    }
    #[cfg(target_os = "macos")]
    // SAFETY: the buffer is a zeroed rusage_info_v2, the struct the V2 flavor fills; the pid is our own.
    unsafe {
        let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
        if libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) == 0 {
            let info = info.assume_init();
            return ((info.ri_phys_footprint >> 20) as usize, (info.ri_resident_size >> 20) as usize, "resident");
        }
    }
    (0, 0, "commit")
}

/// A decoded picture not drawn for this long releases its frames and textures (re-decoded from its bytes).
const DECODED_IDLE: Duration = Duration::from_secs(45);
/// A picture not requested for this long is forgotten, bytes and all.
const BYTES_IDLE: Duration = Duration::from_secs(5 * 60);

/// Releases what nothing asked for since `mark` (taken before redrawing every window) and a while before.
/// Pictures held elsewhere (a backdrop) are kept.
pub fn sweep(mark: Instant, cx: &mut App) -> (usize, usize) {
    sweep_idle(mark, DECODED_IDLE, cx)
}

/// Releases every off-screen decoded picture at once (the window is hidden); re-decoded when shown.
pub fn release_decoded(cx: &mut App) -> usize {
    sweep_idle(Instant::now(), Duration::ZERO, cx).0
}

fn sweep_idle(mark: Instant, decoded_idle: Duration, cx: &mut App) -> (usize, usize) {
    let now = Instant::now();
    let mut undecode = Vec::new();
    let mut forget = Vec::new();
    {
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|url, slot| match slot {
            Slot::Ready(image, used) if *used < mark && Arc::strong_count(image) == 1 => {
                let idle = now.saturating_duration_since(*used);
                if idle >= BYTES_IDLE {
                    forget.push((url.clone(), image.clone()));
                    false
                } else {
                    if idle >= decoded_idle {
                        undecode.push(image.clone());
                    }
                    true
                }
            }
            _ => true,
        });
    }
    if !forget.is_empty() {
        let mut sizes = SIZES.lock().unwrap();
        for (url, _) in &forget {
            sizes.remove(url);
        }
    }
    let mut freed = 0;
    for image in undecode
        .into_iter()
        .chain(forget.iter().map(|(_, i)| i.clone()))
    {
        if let Some(render) = image.loaded_render_image(cx) {
            cx.drop_image(render, None);
            freed += 1;
        }
        image.remove_asset(cx);
    }
    (freed, forget.len())
}

/// Forgets every picture (on-screen ones refetch), freeing decoded frames and textures; returns the count.
pub fn clear(window: &mut gpui::Window, cx: &mut App) -> usize {
    let ready: Vec<Arc<Image>> = {
        let mut cache = CACHE.lock().unwrap();
        // In-flight pictures keep their slot; their answer fills it.
        let urls: Vec<String> = cache
            .iter()
            .filter(|(_, s)| !matches!(s, Slot::Loading))
            .map(|(u, _)| u.clone())
            .collect();
        urls.into_iter()
            .filter_map(|u| match cache.remove(&u) {
                Some(Slot::Ready(image, _)) => Some(image),
                _ => None,
            })
            .collect()
    };
    SIZES.lock().unwrap().clear();
    let count = ready.len();
    for image in ready {
        if let Some(render) = image.clone().get_render_image(window, cx) {
            cx.drop_image(render, Some(window));
        }
        image.remove_asset(cx);
    }
    cx.refresh_windows();
    count
}

/// [`get`] shrunk once, off the UI thread, to twice `size` for pictures drawn far smaller than they are: GPU
/// sampling makes them jagged. The full picture shows until then; animations are left as they are.
pub fn get_small(url: &str, size: f32, cx: &mut App) -> Option<Arc<Image>> {
    if let Some(small) = small_ready(url, size, false, false) {
        return Some(small);
    }
    let original = get(url, cx)?;
    if moves(&original) {
        return Some(original);
    }
    small_of(url, &original, size, false, false, cx).or(Some(original))
}

/// [`get_small`] center-cropped to a square first, for round boxes (a non-square picture came out with square
/// corners). Until ready, a square original shows, a non-square one nothing.
pub fn get_round(url: &str, size: f32, cx: &mut App) -> Option<Arc<Image>> {
    if let Some(small) = small_ready(url, size, true, false) {
        return Some(small);
    }
    let original = get(url, cx)?;
    if moves(&original) {
        return Some(original);
    }
    let square = self::size(url).is_some_and(|(w, h)| w == h);
    small_of(url, &original, size, true, false, cx).or_else(|| square.then_some(original))
}

/// A small still picture: [`get_small`], or a GIF/WebP's first frame shrunk to `size`. Never the animated
/// original: GPUI would keep every full-size frame (a 512 px 40-frame GIF is ~40 MB).
pub fn still(url: &str, size: f32, cx: &mut App) -> Option<Arc<Image>> {
    if let Some(small) = small_ready(url, size, false, true).or_else(|| small_ready(url, size, false, false)) {
        return Some(small);
    }
    let original = get(url, cx)?;
    if moves(&original) {
        return small_of(url, &original, size, false, true, cx);
    }
    small_of(url, &original, size, false, false, cx).or(Some(original))
}

/// A GIF or an animated WebP.
fn moves(image: &Image) -> bool {
    match image.format {
        ImageFormat::Gif => true,
        ImageFormat::Webp => {
            image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&image.bytes[..]))
                .is_ok_and(|d| d.has_animation())
        }
        _ => false,
    }
}

/// `original` shrunk to twice `size` (center-cropped when `square`; `first_frame` of an animation, kept apart
/// from the animation [`get_small`] shows), computed off the UI thread; `None` meanwhile, `original` itself when
/// it can't be shrunk.
fn small_of(
    url: &str,
    original: &Arc<Image>,
    size: f32,
    square: bool,
    first_frame: bool,
    cx: &mut App,
) -> Option<Arc<Image>> {
    let side = small_side(size);
    let key = small_key(url, side, square, first_frame);
    {
        let mut cache = CACHE.lock().unwrap();
        match cache.get_mut(&key) {
            Some(Slot::Ready(image, used)) => {
                *used = Instant::now();
                return Some(image.clone());
            }
            Some(Slot::Broken) => return Some(original.clone()),
            Some(_) => return None,
            None => {
                cache.insert(key.clone(), Slot::Loading);
            }
        }
    }
    let source = original.clone();
    let shrink = cx
        .background_executor()
        .spawn(async move { shrunk(&source, side, square) });
    cx.spawn(async move |cx| {
        let slot = match shrink.await {
            Some(image) => Slot::Ready(Arc::new(image), Instant::now()),
            None => {
                log::warn!("images: could not shrink {key}");
                Slot::Broken
            }
        };
        CACHE.lock().unwrap().insert(key, slot);
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    None
}

/// The cache key of `url` shrunk to `side` (center-cropped when `square`, an animation's `first_frame`).
fn small_key(url: &str, side: u32, square: bool, first_frame: bool) -> String {
    let kind = match (square, first_frame) {
        (true, _) => "sq",
        (false, true) => "still",
        (false, false) => "",
    };
    format!("{url}#small{side}{kind}")
}

/// The shrunk copy [`small_of`] already made, without asking for the original: drawn small, its full-size bytes
/// are then left to go once idle.
fn small_ready(url: &str, size: f32, square: bool, first_frame: bool) -> Option<Arc<Image>> {
    let key = small_key(url, small_side(size), square, first_frame);
    match CACHE.lock().unwrap().get_mut(&key) {
        Some(Slot::Ready(image, used)) => {
            *used = Instant::now();
            Some(image.clone())
        }
        _ => None,
    }
}

/// Kept pixels for a picture drawn `size` px tall: twice that for 2x screens; the GPU halves it cleanly.
pub fn small_side(size: f32) -> u32 {
    ((size * 2.).ceil() as u32).clamp(8, 512)
}

/// `image` (its first frame, for an animated one) with its longer side `side`, as a PNG.
fn shrunk(image: &Image, side: u32, square: bool) -> Option<Image> {
    let mut decoded = image::load_from_memory(&image.bytes).ok()?.into_rgba8();
    let (w, h) = decoded.dimensions();
    let cut = square && w != h;
    if cut {
        let edge = w.min(h);
        decoded = image::imageops::crop_imm(&decoded, (w - edge) / 2, (h - edge) / 2, edge, edge)
            .to_image();
    }
    let out = match shrink_rgba(&decoded, side, image::imageops::FilterType::Lanczos3) {
        Some(out) => out,
        // Small already: kept as is, unless animated or cropped (its first frame or square is wanted).
        None if !moves(image) && !cut => {
            return Some(Image::from_bytes(image.format, image.bytes.clone()));
        }
        None => decoded,
    };
    let mut bytes = Vec::new();
    out.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .ok()?;
    Some(Image::from_bytes(ImageFormat::Png, bytes))
}

/// RGBA/BGRA pixels with the longer side shrunk to `side`, colours weighted by alpha so translucent edges don't
/// darken; `None` when already that small.
pub fn shrink_rgba(
    decoded: &image::RgbaImage,
    side: u32,
    filter: image::imageops::FilterType,
) -> Option<image::RgbaImage> {
    let (w, h) = decoded.dimensions();
    if w.max(h) <= side {
        return None;
    }
    let scale = side as f32 / w.max(h) as f32;
    let (nw, nh) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    let mut premultiplied = image::Rgba32FImage::new(w, h);
    for (from, to) in decoded.pixels().zip(premultiplied.pixels_mut()) {
        let a = from[3] as f32 / 255.;
        *to = image::Rgba([
            from[0] as f32 / 255. * a,
            from[1] as f32 / 255. * a,
            from[2] as f32 / 255. * a,
            a,
        ]);
    }
    let small = image::imageops::resize(&premultiplied, nw, nh, filter);
    let mut out = image::RgbaImage::new(nw, nh);
    for (from, to) in small.pixels().zip(out.pixels_mut()) {
        let a = from[3].clamp(0., 1.);
        let channel = |c: f32| {
            if a > 0. {
                ((c / a).clamp(0., 1.) * 255.).round() as u8
            } else {
                0
            }
        };
        *to = image::Rgba([
            channel(from[0]),
            channel(from[1]),
            channel(from[2]),
            (a * 255.).round() as u8,
        ]);
    }
    Some(out)
}

/// The picture to show for a user: `url`, or Kick's default avatar (picked from `name`) when there is
/// none or it failed to load.
pub fn avatar_or_default(url: &str, name: &str) -> String {
    if url.trim().is_empty() || failed(url) {
        kciktv_core::format::default_avatar_url(name)
    } else {
        url.to_string()
    }
}

/// Whether the picture at `url` failed (for now or for good): not worth waiting for.
pub fn failed(url: &str) -> bool {
    matches!(
        CACHE.lock().unwrap().get(url),
        Some(Slot::Broken | Slot::Failed { .. })
    )
}

fn fetch(
    url: &str,
    key: String,
    tries: u32,
    keep: bool,
    untrusted: bool,
    cx: &mut App,
) -> Option<Arc<Image>> {
    let owned = url.to_string();
    let web = owned.starts_with("https://web.kick.com/");
    let fetch = crate::system::rt::spawn(async move {
        if keep {
            if let Some(bytes) = kept::read(&owned) {
                if let Some(format) = accept(&owned, &bytes, untrusted) {
                    let size = dimensions(&bytes);
                    return (key, Some((200, bytes, size, Some(format))));
                }
            }
        }
        let _turn = if web {
            WEB_TURNS.acquire().await.ok()
        } else {
            None
        };
        if web {
            web_turn().await;
        }
        let mut request = kciktv_core::http::Request::get(owned.clone())
            .header("Accept", "image/*,*/*")
            .max_body(MAX_PICTURE_BYTES);
        if untrusted {
            request = request.public_only();
        }
        let reply = crate::system::rt::http().send_bytes(request).await;
        if web {
            let refused =
                matches!(&reply, Ok(r) if r.status == 429 && format_of(&r.bytes).is_none());
            web_answered(refused);
        }
        let reply = match reply {
            Ok(r) => {
                let ok = (200..300).contains(&r.status);
                // web.kick.com sometimes answers a thumbnail 429 with the picture itself in the body.
                let format = if ok || r.status == 429 {
                    accept(&owned, &r.bytes, untrusted)
                } else {
                    None
                };
                let size = format.and_then(|_| dimensions(&r.bytes));
                if keep && ok && format.is_some() {
                    kept::write(&owned, &r.bytes);
                }
                Some((r.status, r.bytes, size, format))
            }
            // Network trouble is retried; too big or a refused address never is.
            Err(kciktv_core::KickError::Network(_) | kciktv_core::KickError::Timeout) => None,
            Err(_) => Some((0, Vec::new(), None, None)),
        };
        (key, reply)
    });
    cx.spawn(async move |cx| {
        let Some((url, reply)) = fetch.await else {
            return;
        };
        // web.kick.com refusals are waited out at its gate, so retry soon rather than after a back-off of its own
        // that leaves it blank long after the gate opened.
        let retry = |tries: u32| {
            let wait = if web {
                Duration::from_secs(2)
            } else {
                backoff(tries)
            };
            Slot::Failed {
                tries: tries + 1,
                retry_at: Instant::now() + wait,
            }
        };
        if let Some((_, _, Some(size), _)) = &reply {
            SIZES.lock().unwrap().insert(url.clone(), *size);
        }
        let slot = match reply {
            Some((status, bytes, _, Some(format)))
                if (200..300).contains(&status) || status == 429 =>
            {
                Slot::Ready(Arc::new(Image::from_bytes(format, bytes)), Instant::now())
            }
            Some((status, ..)) if (200..300).contains(&status) => Slot::Broken,
            Some((status, ..)) if status == 429 || status >= 500 => retry(tries),
            Some(_) => Slot::Broken,
            None => retry(tries),
        };
        let wait = match &slot {
            Slot::Failed { retry_at, .. } => {
                Some(retry_at.saturating_duration_since(Instant::now()))
            }
            _ => None,
        };
        CACHE.lock().unwrap().insert(url, slot);
        let _ = cx.update(|cx| cx.refresh_windows());
        // Redraw once the back-off ends so whoever still shows the picture requests it again.
        if let Some(wait) = wait {
            cx.background_executor().timer(wait).await;
            let _ = cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    None
}

/// Disk cache across runs (`<cache dir>/KCIKTV/pictures`): written once when first fetched; past
/// [`kept::MAX_BYTES`] the oldest go (checked once per run).
mod kept {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    pub const MAX_BYTES: u64 = 40 * 1024 * 1024;
    /// Bigger pictures aren't kept.
    const MAX_FILE: usize = 2 * 1024 * 1024;

    fn dir() -> Option<&'static PathBuf> {
        static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = dirs::cache_dir()?.join(crate::system::secret::app_dir_name()).join("pictures");
            std::fs::create_dir_all(&dir).ok()?;
            prune(&dir);
            Some(dir)
        })
        .as_ref()
    }

    /// FNV-1a: a file name that stays stable across builds.
    fn name(url: &str) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in url.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        format!("{h:016x}")
    }

    pub fn read(url: &str) -> Option<Vec<u8>> {
        std::fs::read(dir()?.join(name(url))).ok()
    }

    pub fn write(url: &str, bytes: &[u8]) {
        if bytes.len() > MAX_FILE {
            return;
        }
        let Some(dir) = dir() else { return };
        let path = dir.join(name(url));
        if path.exists() {
            return;
        }
        // Atomic: written aside, then moved in.
        let tmp = dir.join(format!("{}.tmp", name(url)));
        if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Over the cap: the least recently written go, down to three quarters of it.
    fn prune(dir: &PathBuf) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                meta.is_file().then(|| {
                    (
                        meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                        meta.len(),
                        e.path(),
                    )
                })
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= MAX_BYTES {
            return;
        }
        files.sort_by_key(|f| f.0);
        for (_, len, path) in files {
            if total <= MAX_BYTES / 4 * 3 {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}

#[cfg(test)]
mod shrink_tests {
    use super::*;

    #[test]
    fn remote_svgs_are_refused_unless_ours_and_self_contained() {
        let plain = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><defs><linearGradient id="g"/></defs><rect fill="url(#g)" width="16" height="16"/><use href="#g"/></svg>"##;
        let kick = "https://static.kick.com/gamification/streaks/a.svg";
        assert_eq!(accept(kick, plain, false), Some(ImageFormat::Svg));
        assert_eq!(
            accept("https://cdn.blerp.com/x/beet.svg", plain, false),
            Some(ImageFormat::Svg)
        );
        // A stranger's page, any other host, or a look-alike host.
        assert_eq!(accept(kick, plain, true), None);
        assert_eq!(accept("https://evil.com/a.svg", plain, false), None);
        assert_eq!(accept("https://kick.com.evil.com/a.svg", plain, false), None);
        assert_eq!(accept("http://static.kick.com/a.svg", plain, false), None);
        for bad in [
            r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="\\host\share\x.png"/></svg>"#,
            r#"<svg xmlns:x="http://www.w3.org/1999/xlink"><use x:href = 'file:///C:/a.svg#x'/></svg>"#,
            r#"<svg><use xlink:href="&#92;&#92;host\a#x"/></svg>"#,
            r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x SYSTEM "file:///C:/x">]><svg>&x;</svg>"#,
            r#"<svg><foreignObject><div/></foreignObject></svg>"#,
            r#"<svg><filter><feImage href="https://evil.com/x.png"/></filter></svg>"#,
            r#"<svg><rect fill="url( 'https://evil.com/x' )"/></svg>"#,
            r#"<svg><style>@import url(x.css);</style></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="100000"></svg>"#,
        ] {
            assert_eq!(accept(kick, bad.as_bytes(), false), None, "{bad}");
        }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::new(w, h)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    /// A GIF of `frames` 1×1 frames on a `w`×`h` canvas (its blocks only, written by hand).
    fn gif(w: u16, h: u16, frames: usize) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0]);
        for _ in 0..frames {
            b.extend_from_slice(&[0x21, 0xf9, 4, 0, 0, 0, 0, 0]);
            b.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            b.extend_from_slice(&[2, 2, 0x4c, 0x01, 0]);
        }
        b.push(0x3b);
        b
    }

    #[test]
    fn huge_pictures_are_refused() {
        let url = "https://files.kick.com/emotes/1/fullsize";
        assert_eq!(accept(url, &png(64, 64), false), Some(ImageFormat::Png));
        assert_eq!(accept(url, &png(4097, 1), false), None);
        assert_eq!(gif_pixels(&gif(100, 100, 3)), Some(30_000));
        assert_eq!(accept(url, &gif(100, 100, 3), false), Some(ImageFormat::Gif));
        // A 4096² canvas × 5 frames is 80 M px.
        assert_eq!(gif_pixels(&gif(4096, 4096, 5)), None);
        assert_eq!(accept(url, &gif(4096, 4096, 5), false), None);
        assert_eq!(accept(url, &gif(5000, 10, 1), false), None);
        let mut bmp = vec![0u8; 54];
        bmp[..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&5000i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-10i32).to_le_bytes());
        assert_eq!(accept(url, &bmp, false), None);
        bmp[18..22].copy_from_slice(&50i32.to_le_bytes());
        assert_eq!(accept(url, &bmp, false), Some(ImageFormat::Bmp));
    }

    #[test]
    fn a_big_badge_is_shrunk_without_dark_edges() {
        // A pink disc on a transparent square, 256 px like Kick's level badges.
        let mut picture = image::RgbaImage::new(256, 256);
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            let (dx, dy) = (x as f32 - 127.5, y as f32 - 127.5);
            *pixel = if dx * dx + dy * dy < 120. * 120. {
                image::Rgba([236, 72, 153, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            };
        }
        let mut bytes = Vec::new();
        picture
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let small = shrunk(&Image::from_bytes(ImageFormat::Png, bytes), 40, false).unwrap();
        let small = image::load_from_memory(&small.bytes).unwrap().into_rgba8();
        assert_eq!(small.dimensions(), (40, 40));
        assert_eq!(small.get_pixel(0, 0)[3], 0, "the corner stays see-through");
        // Along the disc's edge the colour stays pink however translucent it gets.
        for pixel in small.pixels().filter(|p| p[3] > 40 && p[3] < 220) {
            assert!(
                pixel[0] > 200 && pixel[2] > 120,
                "edge kept its colour: {pixel:?}"
            );
        }
    }
}
