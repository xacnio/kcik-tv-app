//! Pictures over a past broadcast's seek bar. Kick's VODs are Amazon IVS recordings, which keep a
//! still of the stream every minute next to the video (`<recording>/media/thumbnails/thumbN.jpg`,
//! full size). They are fetched as the mouse asks for them, shrunk, and kept for the one VOD open.

use gpui::{App, RenderImage};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};

/// IVS's default: one still a minute.
const INTERVAL: f64 = 60.;
/// The size they are kept at.
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
/// Stills kept on the GPU (the oldest go).
const KEEP: usize = 48;

enum Slot {
    Loading,
    Ready(Arc<RenderImage>),
    Missing,
}

#[derive(Default)]
struct State {
    /// The recording the stills are of.
    base: String,
    slots: HashMap<u32, Slot>,
    /// Ready stills, oldest first.
    order: VecDeque<u32>,
    /// Stills to free on the GPU.
    drop_later: Vec<Arc<RenderImage>>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

/// The recording's folder in a VOD rendition URL (`…/<recording>/media/hls/720p60/playlist.m3u8`).
pub fn base_of(media_url: &str) -> Option<String> {
    let at = media_url.find("/media/hls/")?;
    let base = &media_url[..at];
    base.starts_with("https://").then(|| base.to_string())
}

fn free(cx: &mut App) {
    let images = std::mem::take(&mut STATE.lock().unwrap().drop_later);
    for image in images {
        cx.drop_image(image, None);
    }
}

/// Lets go of the stills (the VOD closed or changed).
pub fn clear(cx: &mut App) {
    {
        let mut s = STATE.lock().unwrap();
        let old: Vec<_> = s
            .slots
            .drain()
            .filter_map(|(_, slot)| {
                if let Slot::Ready(i) = slot {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        s.drop_later.extend(old);
        s.order.clear();
        s.base.clear();
    }
    free(cx);
}

/// The still `seconds` into recording `base`, or the nearest loaded one while it loads.
pub fn get(base: &str, seconds: f64, cx: &mut App) -> Option<Arc<RenderImage>> {
    let index = (seconds.max(0.) / INTERVAL).floor() as u32;
    let wanted = {
        let mut s = STATE.lock().unwrap();
        if s.base != base {
            let old: Vec<_> = s
                .slots
                .drain()
                .filter_map(|(_, slot)| {
                    if let Slot::Ready(i) = slot {
                        Some(i)
                    } else {
                        None
                    }
                })
                .collect();
            s.drop_later.extend(old);
            s.order.clear();
            s.base = base.to_string();
        }
        match s.slots.get(&index) {
            Some(Slot::Ready(image)) => return Some(image.clone()),
            Some(Slot::Loading | Slot::Missing) => false,
            None => {
                s.slots.insert(index, Slot::Loading);
                true
            }
        }
    };
    free(cx);
    if wanted {
        fetch(base.to_string(), index, cx);
    }
    // Meanwhile the closest still there is (a minute off reads better than nothing).
    let s = STATE.lock().unwrap();
    s.order
        .iter()
        .min_by_key(|i| i.abs_diff(index))
        .filter(|i| i.abs_diff(index) <= 2)
        .and_then(|i| match s.slots.get(i) {
            Some(Slot::Ready(image)) => Some(image.clone()),
            _ => None,
        })
}

fn fetch(base: String, index: u32, cx: &mut App) {
    let url = format!("{base}/media/thumbnails/thumb{index}.jpg");
    let job = crate::system::rt::spawn(async move {
        let request = kciktv_core::http::Request::get(url).header("Accept", "image/*,*/*");
        let reply = crate::system::rt::http().send_bytes(request).await.ok()?;
        if !(200..300).contains(&reply.status) {
            return None;
        }
        shrink(&reply.bytes)
    });
    cx.spawn(async move |cx| {
        let made = job.await.flatten();
        {
            let mut s = STATE.lock().unwrap();
            if s.base != base {
                if let Some(image) = made {
                    s.drop_later.push(Arc::new(image));
                }
                return;
            }
            match made {
                Some(image) => {
                    s.slots.insert(index, Slot::Ready(Arc::new(image)));
                    s.order.push_back(index);
                    while s.order.len() > KEEP {
                        if let Some(old) = s.order.pop_front() {
                            if let Some(Slot::Ready(image)) = s.slots.remove(&old) {
                                s.drop_later.push(image);
                            }
                        }
                    }
                }
                None => {
                    s.slots.insert(index, Slot::Missing);
                }
            }
        }
        let _ = cx.update(|cx| {
            free(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// A JPEG still as a small BGRA picture for GPUI.
fn shrink(bytes: &[u8]) -> Option<RenderImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    let mut small = picture
        .resize_exact(WIDTH, HEIGHT, image::imageops::FilterType::Triangle)
        .into_rgba8();
    for pixel in small.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(RenderImage::new(vec![image::Frame::new(small)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_recording_folder() {
        let url = "https://stream.kick.com/3c81/ivs/v1/1962/6dnI/2026/12/25/13/12/qEXY/media/hls/720p60/playlist.m3u8";
        assert_eq!(
            base_of(url).as_deref(),
            Some("https://stream.kick.com/3c81/ivs/v1/1962/6dnI/2026/12/25/13/12/qEXY")
        );
        assert_eq!(base_of("https://example.com/video.mp4"), None);
    }
}
