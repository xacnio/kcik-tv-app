//! The window's position and size, saved to `window.json` shortly after it stops moving and restored at the next
//! start on a monitor that still exists.

use gpui::{App, Bounds, DisplayId, Pixels, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const DEFAULT_W: f32 = 1360.;
const DEFAULT_H: f32 = 820.;
pub const MIN_W: f32 = 900.;
pub const MIN_H: f32 = 560.;

/// In logical pixels: the restored (not maximized) rectangle, and whether it was maximized.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

/// A rectangle (x, y, width, height).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn overlap(&self, o: &Rect) -> f32 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if w > 0. && h > 0. { w * h } else { 0. }
    }
}

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("window.json"))
}

fn load() -> Option<Saved> {
    let saved: Saved = serde_json::from_str(&std::fs::read_to_string(path()?).ok()?).ok()?;
    [saved.x, saved.y, saved.width, saved.height]
        .iter()
        .all(|v| v.is_finite())
        .then_some(saved)
}

/// Fits `saved` wholly on the monitor it overlaps most (else the first); returns the rectangle and monitor index.
fn fit(saved: &Saved, monitors: &[Rect]) -> Option<(Rect, usize)> {
    let want = Rect {
        x: saved.x,
        y: saved.y,
        w: saved.width.max(MIN_W),
        h: saved.height.max(MIN_H),
    };
    let (index, best) = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| (i, want.overlap(m)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let m = monitors[index];
    let w = want.w.min(m.w);
    let h = want.h.min(m.h);
    let (x, y) = if best > 0. {
        (
            want.x.clamp(m.x, m.x + m.w - w),
            want.y.clamp(m.y, m.y + m.h - h),
        )
    } else {
        // Off every monitor (one was unplugged): centred on the first.
        (m.x + (m.w - w) / 2., m.y + (m.h - h) / 2.)
    };
    Some((Rect { x, y, w, h }, index))
}

/// The bounds (and monitor) to open the window with: the saved ones, or centred at the default size.
pub fn initial(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let fallback = (
        WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(DEFAULT_W), px(DEFAULT_H)),
            cx,
        )),
        None,
    );
    let Some(saved) = load() else { return fallback };
    let displays = cx.displays();
    let monitors: Vec<Rect> = displays
        .iter()
        .map(|d| {
            let b = d.bounds();
            Rect {
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                w: f32::from(b.size.width),
                h: f32::from(b.size.height),
            }
        })
        .collect();
    let Some((r, index)) = fit(&saved, &monitors) else {
        return fallback;
    };
    let bounds = Bounds {
        origin: point(px(r.x), px(r.y)),
        size: size(px(r.w), px(r.h)),
    };
    let bounds = if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    (bounds, displays.get(index).map(|d| d.id()))
}

static PENDING: Mutex<Option<Saved>> = Mutex::new(None);
static SCHEDULED: AtomicBool = AtomicBool::new(false);

/// Notes the window's place after a move or resize; written to disk shortly after (once per burst).
pub fn changed(window: &Window, cx: &mut App) {
    // Minimized or full screen: keep what was there before.
    if window.is_fullscreen() || minimized(window) {
        return;
    }
    let (bounds, maximized): (Bounds<Pixels>, bool) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) => (b, true),
        WindowBounds::Fullscreen(_) => return,
    };
    let saved = Saved {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        maximized,
    };
    if saved.width < 100. || saved.height < 100. {
        return;
    }
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(saved);
    if SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(800))
            .await;
        SCHEDULED.store(false, Ordering::Release);
        flush();
    })
    .detach();
}

/// Writes the last noted place now, if any.
pub fn flush() {
    let Some(saved) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let Some(p) = path() else { return };
    if let Ok(json) = serde_json::to_vec_pretty(&saved) {
        if let Err(e) = crate::system::secret::write_private(&p, &json) {
            log::warn!("saving the window's place failed: {e}");
        }
    }
}

#[cfg(windows)]
fn minimized(window: &Window) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    // SAFETY: a read-only query on our own window.
    crate::system::tray::hwnd(window).is_some_and(|h| unsafe { IsIconic(h) }.as_bool())
}

#[cfg(not(windows))]
fn minimized(_window: &Window) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Rect = Rect {
        x: 0.,
        y: 0.,
        w: 1920.,
        h: 1080.,
    };
    const TWO: Rect = Rect {
        x: 1920.,
        y: 0.,
        w: 1280.,
        h: 720.,
    };

    fn saved(x: f32, y: f32, width: f32, height: f32) -> Saved {
        Saved {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn keeps_a_visible_window() {
        assert_eq!(
            fit(&saved(100., 80., 1200., 800.), &[ONE, TWO]),
            Some((
                Rect {
                    x: 100.,
                    y: 80.,
                    w: 1200.,
                    h: 800.
                },
                0
            ))
        );
    }

    #[test]
    fn moves_onto_the_monitor_it_overlaps_most() {
        // Mostly on the second monitor and hanging off its right edge.
        let (r, i) = fit(&saved(2400., 100., 1000., 600.), &[ONE, TWO]).unwrap();
        assert_eq!(i, 1);
        assert_eq!(
            r,
            Rect {
                x: 2200.,
                y: 100.,
                w: 1000.,
                h: 600.
            }
        );
    }

    #[test]
    fn shrinks_to_the_monitor_and_recentres_a_lost_window() {
        let (r, i) = fit(&saved(5000., 5000., 3000., 2000.), &[ONE]).unwrap();
        assert_eq!(i, 0);
        assert_eq!(
            r,
            Rect {
                x: 0.,
                y: 0.,
                w: 1920.,
                h: 1080.
            }
        );
        let (r, _) = fit(&saved(-4000., 0., 1000., 700.), &[ONE]).unwrap();
        assert_eq!(
            r,
            Rect {
                x: 460.,
                y: 190.,
                w: 1000.,
                h: 700.
            }
        );
        assert_eq!(fit(&saved(0., 0., 800., 600.), &[]), None);
    }
}
