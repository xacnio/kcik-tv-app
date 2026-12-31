//! The ambient backdrop behind every page: faint static light on a dark base, or the page's own picture
//! blurred and darkened. Pages claim it with [`set_image`] in their render; unclaimed pages get the aurora.

use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, BoxShadow, ContentMask, Corners, IntoElement, Pixels, RenderImage, Styled, Window,
    canvas, hsla, point, px, size,
};

use crate::ui::theme;

/// The cross-fade between pictures (and to / from the aurora).
const FADE: Duration = Duration::from_millis(400);
/// Longer side of the copy that gets blurred: it's blurred anyway, and smaller is faster.
const BLUR_SIZE: u32 = 320;
/// The blur's standard deviation at `BLUR_SIZE` (about 1/18 of the picture).
const BLUR_SIGMA: f32 = 18.;
/// Brightness kept (the rest is darkened away) so glass and text stay readable.
const KEEP: f32 = 0.3;
/// Colour kept from the picture (1: as is, 0: grey).
const SATURATION: f32 = 0.45;
/// Blurred copies kept on the GPU.
const CACHE_MAX: usize = 6;

#[derive(Default)]
struct State {
    page: Option<String>,
    /// What shows for it: the page's picture, the user's own (`file:` key) or `None` (the clouds).
    wanted: Option<String>,
    /// Fading in until `changed_at + FADE`.
    shown: Option<(String, Arc<RenderImage>)>,
    /// The picture fading out under it (or into the aurora).
    leaving: Option<Arc<RenderImage>>,
    changed_at: Option<Instant>,
    /// Blurred copies, oldest first.
    cache: Vec<(String, Arc<RenderImage>)>,
    busy: Option<String>,
    /// URLs that could not be decoded, never retried.
    failed: Vec<String>,
    /// A page change happened and no page has claimed the backdrop since.
    unclaimed: bool,
    /// Copies to free on the GPU, evicted from the cache while still painted.
    drop_later: Vec<Arc<RenderImage>>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

fn state() -> MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Shows `url`'s picture blurred behind the page, `None` the aurora. Cheap to call on every render.
pub fn set_image(url: Option<&str>, cx: &mut App) {
    let url = url.filter(|u| !u.is_empty());
    let changed = {
        let mut s = state();
        s.unclaimed = false;
        if s.page.as_deref() == url {
            return;
        }
        s.page = url.map(str::to_owned);
        s.wanted = resolve(s.page.as_deref());
        s.settle()
    };
    if changed {
        cx.refresh_windows();
    }
    pump(cx);
}

/// Forgets blurred copies that aren't on screen.
pub fn clear(cx: &mut App) {
    {
        let mut s = state();
        let shown = s.shown.as_ref().map(|(key, _)| key.clone());
        let (keep, drop): (Vec<_>, Vec<_>) = std::mem::take(&mut s.cache)
            .into_iter()
            .partition(|(key, _)| Some(key) == shown.as_ref());
        s.cache = keep;
        s.failed.clear();
        s.drop_later
            .extend(drop.into_iter().map(|(_, image)| image));
    }
    free(cx);
}

/// Settings › Appearance changed: the backdrop follows.
pub fn appearance_changed(cx: &mut App) {
    {
        let mut s = state();
        let wanted = resolve(s.page.as_deref());
        if s.wanted != wanted {
            s.wanted = wanted;
            s.settle();
        }
    }
    pump(cx);
}

/// The page's picture unless pictures are off; else the user's own picture, if any.
fn resolve(page: Option<&str>) -> Option<String> {
    let a = crate::ui::appearance::get();
    if let Some(url) = page.filter(|_| a.page_pictures) {
        return Some(url.to_string());
    }
    match (&a.backdrop, &a.image) {
        (crate::ui::appearance::Backdrop::Image, Some(path)) => Some(format!(
            "{FILE}{:.2}|{:.2}|{path}",
            a.image_blur, a.image_dim
        )),
        _ => None,
    }
}

/// Key prefix of the user's own picture: `file:<blur>|<dim>|<path>`.
const FILE: &str = "file:";

fn parse_file_key(key: &str) -> Option<(f32, f32, String)> {
    let mut parts = key.strip_prefix(FILE)?.splitn(3, '|');
    let blur = parts.next()?.parse().ok()?;
    let dim = parts.next()?.parse().ok()?;
    Some((blur, dim, parts.next()?.to_string()))
}

/// Called on every page change: the next page claims the backdrop or the aurora returns once it has drawn.
pub fn page_changed() {
    state().unclaimed = true;
}

impl State {
    /// Shows `wanted` if it's ready (or the aurora for `None`); returns whether anything changed.
    fn settle(&mut self) -> bool {
        let target = match self.wanted.clone() {
            None => None,
            Some(url) => match self.cache.iter().find(|(u, _)| *u == url) {
                Some((_, image)) => Some((url, image.clone())),
                // Not blurred yet: the current picture stays until it is.
                None => return false,
            },
        };
        if self.shown.as_ref().map(|(u, _)| u) == target.as_ref().map(|(u, _)| u) {
            return false;
        }
        // Mid-fade, the half-faded picture is dropped rather than stacking a third layer.
        self.leaving = self.shown.take().map(|(_, image)| image);
        self.shown = target;
        self.changed_at = Some(Instant::now());
        true
    }

    fn fade(&self) -> f32 {
        self.changed_at.map_or(1., |at| {
            (at.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.)
        })
    }
}

/// Starts blurring the wanted picture once its bytes arrive (`images::get` redraws when they come).
fn pump(cx: &mut App) {
    let url = {
        let s = state();
        match &s.wanted {
            Some(url)
                if s.busy.is_none()
                    && !s.failed.contains(url)
                    && !s.cache.iter().any(|(u, _)| u == url) =>
            {
                url.clone()
            }
            _ => return,
        }
    };
    let own = parse_file_key(&url);
    let picture = match &own {
        Some(_) => None,
        None => match crate::ui::images::get(&url, cx) {
            Some(picture) => Some(picture),
            None => return,
        },
    };
    state().busy = Some(url.clone());
    cx.spawn(async move |cx| {
        let made = cx
            .background_executor()
            .spawn(async move {
                match (own, picture) {
                    (Some((soft, dim, path)), _) => std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| blur_own(&bytes, soft, dim)),
                    (None, Some(picture)) => blur(&picture.bytes),
                    (None, None) => None,
                }
            })
            .await;
        let _ = cx.update(|cx| {
            {
                let mut s = state();
                s.busy = None;
                match made {
                    Some(image) => {
                        // The user's own picture is large: one copy (moving its sliders makes new ones).
                        if url.starts_with(FILE) {
                            let (old, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut s.cache)
                                .into_iter()
                                .partition(|(key, _)| key.starts_with(FILE));
                            s.cache = keep;
                            s.drop_later.extend(old.into_iter().map(|(_, image)| image));
                        }
                        s.cache.push((url.clone(), Arc::new(image)));
                        while s.cache.len() > CACHE_MAX {
                            let (_, old) = s.cache.remove(0);
                            s.drop_later.push(old);
                        }
                        s.settle();
                    }
                    None => s.failed.push(url),
                }
            }
            free(cx);
            cx.refresh_windows();
            // The page may have moved on meanwhile.
            pump(cx);
        });
    })
    .detach();
}

/// The picture behind a player while its stream opens: the last thumbnail, blurred but in its colours.
#[derive(Default)]
struct Stage {
    url: String,
    picture: Option<Arc<RenderImage>>,
    busy: bool,
    failed: bool,
}

static STAGE: LazyLock<Mutex<Stage>> = LazyLock::new(Default::default);

/// `url`'s picture blurred for a player's opening (`None` until ready); only the latest URL is kept.
pub fn stage_picture(url: &str, cx: &mut App) -> Option<Arc<RenderImage>> {
    if url.is_empty() {
        return None;
    }
    let old = {
        let mut s = STAGE.lock().unwrap_or_else(|p| p.into_inner());
        if s.url == url {
            if s.picture.is_some() || s.busy || s.failed {
                return s.picture.clone();
            }
            None
        } else {
            let old = s.picture.take();
            *s = Stage {
                url: url.to_string(),
                ..Default::default()
            };
            old
        }
    };
    if let Some(old) = old {
        cx.drop_image(old, None);
    }
    let picture = crate::ui::images::get(url, cx)?;
    STAGE.lock().unwrap_or_else(|p| p.into_inner()).busy = true;
    let url = url.to_string();
    cx.spawn(async move |cx| {
        let made = cx
            .background_executor()
            .spawn(async move { blur_with(&picture.bytes, 480, 4., 0.85, 1.05) })
            .await;
        let _ = cx.update(|cx| {
            {
                let mut s = STAGE.lock().unwrap_or_else(|p| p.into_inner());
                if s.url != url {
                    return;
                }
                s.busy = false;
                match made {
                    Some(image) => s.picture = Some(Arc::new(image)),
                    None => s.failed = true,
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

/// Frees evicted copies that are no longer painted.
fn free(cx: &mut App) {
    let free: Vec<_> = {
        let mut s = state();
        if s.drop_later.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut s.drop_later);
        let painted = |image: &Arc<RenderImage>| {
            s.shown
                .as_ref()
                .is_some_and(|(_, shown)| Arc::ptr_eq(shown, image))
                || s.leaving
                    .as_ref()
                    .is_some_and(|leaving| Arc::ptr_eq(leaving, image))
        };
        let (keep, free): (Vec<_>, Vec<_>) = pending.into_iter().partition(|image| painted(image));
        s.drop_later = keep;
        free
    };
    for image in free {
        cx.drop_image(image, None);
    }
}

/// Decodes, shrinks, blurs and darkens a picture; BGRA for GPUI.
fn blur(bytes: &[u8]) -> Option<RenderImage> {
    blur_with(bytes, BLUR_SIZE, BLUR_SIGMA, KEEP, SATURATION)
}

/// [`blur`] with its own size (longer side), softness, brightness kept and colour kept.
fn blur_with(
    bytes: &[u8],
    size: u32,
    sigma: f32,
    keep: f32,
    saturation: f32,
) -> Option<RenderImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    let small = picture
        .resize(size, size, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let mut blurred = image::imageops::fast_blur(&small, sigma);
    for pixel in blurred.chunks_exact_mut(4) {
        // Darkened (and mostly greyed for the backdrop), then RGBA → BGRA.
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let tone = |c: f32| ((luma + (c - luma) * saturation) * keep).clamp(0., 255.) as u8;
        let (r, g, b) = (tone(r), tone(g), tone(b));
        pixel[0] = b;
        pixel[1] = g;
        pixel[2] = r;
        pixel[3] = 255;
    }
    Some(RenderImage::new(vec![image::Frame::new(blurred)]))
}

/// The user's own picture, `soft` (0–1) blurred and `dim` (0–1) darkened, colours kept; BGRA.
fn blur_own(bytes: &[u8], soft: f32, dim: f32) -> Option<RenderImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    // Sharp pictures keep their detail; blurred ones need fewer pixels.
    let longest = if soft < 0.05 {
        2560
    } else {
        (1600. - soft * 1000.) as u32
    };
    let picture = if picture.width().max(picture.height()) > longest {
        picture.resize(longest, longest, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.into_rgba8();
    let sigma = soft * rgba.width().max(rgba.height()) as f32 * 0.03;
    let mut out = if sigma >= 0.5 {
        image::imageops::fast_blur(&rgba, sigma)
    } else {
        rgba
    };
    let keep = 1. - dim.clamp(0., 1.) * 0.9;
    for pixel in out.chunks_exact_mut(4) {
        let [r, g, b] =
            [pixel[0], pixel[1], pixel[2]].map(|c| (f32::from(c) * keep).clamp(0., 255.) as u8);
        pixel[0] = b;
        pixel[1] = g;
        pixel[2] = r;
        pixel[3] = 255;
    }
    Some(RenderImage::new(vec![image::Frame::new(out)]))
}

/// (centre as a window fraction, radius px at 1100 px width, colour, strength); faint neutral light only.
const CLOUDS: [((f32, f32), f32, u32, f32); 2] = [
    ((0.55, -0.05), 620., 0xffffff, 0.035),
    // A fainter one low on the left, so the black isn't flat.
    ((0.05, 1.0), 520., 0xffffff, 0.02),
];

/// The backdrop, drawn first by the root, filling the window.
pub fn layer(cx: &mut App) -> impl IntoElement {
    pump(cx);
    canvas(
        |_, _, _| (),
        |bounds, _, window, cx| {
            // Pages have rendered by now: one that didn't claim the backdrop gets the aurora.
            let resolved = {
                let mut s = state();
                if s.unclaimed {
                    s.unclaimed = false;
                    s.page = None;
                    s.wanted = resolve(None);
                    s.settle()
                } else {
                    false
                }
            };
            if resolved {
                window.request_animation_frame();
            }
            paint(bounds, window);
            free(cx);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn ease(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn paint(bounds: Bounds<Pixels>, window: &mut Window) {
    let (shown, own, leaving, t) = {
        let mut s = state();
        let t = s.fade();
        if t >= 1. {
            s.leaving = None;
        }
        let own = s
            .shown
            .as_ref()
            .is_some_and(|(key, _)| key.starts_with(FILE));
        (
            s.shown.as_ref().map(|(_, image)| image.clone()),
            own,
            s.leaving.clone(),
            t,
        )
    };
    let look = crate::ui::appearance::get();
    if t < 1. {
        // One-shot: frames only until the fade ends.
        window.request_animation_frame();
    }
    let t = ease(t);
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        // Opaque even when frosted: the desktop showing through would tint the black.
        let base = theme::alpha(look.base, 1.);
        window.paint_quad(gpui::fill(bounds, base));
        let covered = shown.is_some() && t >= 1. || leaving.is_some() && shown.is_some();
        if !covered {
            match look.backdrop {
                crate::ui::appearance::Backdrop::Plain => {}
                crate::ui::appearance::Backdrop::Glow => {
                    aurora(bounds, Some(theme::accent_hex()), window)
                }
                _ => aurora(bounds, None, window),
            }
        }
        if let Some(image) = &leaving {
            let fade = if shown.is_some() { 1. } else { 1. - t };
            picture(bounds, image, fade, true, window);
        }
        if let Some(image) = &shown {
            // The user's own picture is already as dark as they chose.
            picture(bounds, image, t, !own, window);
        }
    });
}

/// One disc per cloud blurred by the GPU shadow shader (keycove's `aurora`), in `tint` instead of white when given.
fn aurora(bounds: Bounds<Pixels>, tint: Option<u32>, window: &mut Window) {
    let scale = (f32::from(bounds.size.width) / 1100.).clamp(0.8, 1.8);
    for &((x, y), radius, color, strength) in &CLOUDS {
        let radius = radius * scale;
        let center = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
        let core = radius * 0.55;
        let disc = Bounds::new(
            center - point(px(core), px(core)),
            size(px(2. * core), px(2. * core)),
        );
        window.paint_shadows(
            disc,
            Corners::all(px(core)),
            &[BoxShadow {
                color: match tint {
                    Some(tint) => theme::alpha(tint, strength * 4.),
                    None => theme::alpha(color, strength),
                },
                offset: point(px(0.), px(0.)),
                blur_radius: px(radius * 0.25),
                spread_radius: px(0.),
            }],
        );
    }
}

/// The blurred picture covering the window, with a veil darker toward the bottom.
fn picture(
    bounds: Bounds<Pixels>,
    image: &Arc<RenderImage>,
    opacity: f32,
    veil: bool,
    window: &mut Window,
) {
    if opacity <= 0. {
        return;
    }
    let natural = image.size(0);
    let (iw, ih) = (
        natural.width.0.max(1) as f32,
        natural.height.0.max(1) as f32,
    );
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let cover = (w / iw).max(h / ih);
    let (dw, dh) = (iw * cover, ih * cover);
    let dest = Bounds::new(
        bounds.origin + point(px((w - dw) / 2.), px((h - dh) / 2.)),
        size(px(dw), px(dh)),
    );
    window.with_element_opacity(Some(opacity), |window| {
        let _ = window.paint_image(dest, Corners::default(), image.clone(), 0, false);
        if !veil {
            return;
        }
        window.paint_quad(gpui::fill(
            bounds,
            gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(hsla(0., 0., 0., 0.18), 0.),
                gpui::linear_color_stop(hsla(0., 0., 0., 0.5), 1.),
            ),
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_makes_a_dark_bgra_copy() {
        let mut png = Vec::new();
        let source = image::RgbaImage::from_pixel(640, 360, image::Rgba([255, 0, 0, 255]));
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let made = blur(&png).expect("decodes");
        let size = made.size(0);
        assert_eq!((size.width.0, size.height.0), (320, 180));
        let bytes = made.as_bytes(0).unwrap();
        // BGRA: red ends up in the third byte, darkened and mostly greyed (still the strongest channel).
        assert!(bytes[2] < 80 && bytes[2] > bytes[1] && bytes[1] == bytes[0] && bytes[3] == 255);
    }

    #[test]
    fn unknown_bytes_are_refused() {
        assert!(blur(b"not a picture").is_none());
    }
}
