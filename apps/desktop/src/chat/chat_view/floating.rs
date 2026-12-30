//! Floating emotes: emotes from new messages rise over the video and fade out (off by default). A small view
//! of its own, so moving them redraws only the video side; its clock runs only while any emote floats.

use super::frames;
use gpui::{
    Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, img, px,
    relative,
};
use std::time::{Duration, Instant};

/// At most this many at once.
const MAX: usize = 12;
/// How often they move (about 30 frames a second).
const TICK: Duration = Duration::from_millis(33);
/// They fade over their last this many ms.
const FADE_MS: f32 = 1200.;

struct Floater {
    url: SharedString,
    born: Instant,
    life_ms: f32,
    /// Start across the width (0–1), rise (share of the height), sway distance and speed (px, rad/s), and size.
    x: f32,
    rise: f32,
    sway: f32,
    sway_speed: f32,
    size: f32,
    /// The size its frames were decoded at.
    side: u32,
}

pub struct FloatingLayer {
    items: Vec<Floater>,
    ticking: bool,
    start: Instant,
    seed: u64,
}

impl FloatingLayer {
    pub(super) fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        FloatingLayer {
            items: Vec::new(),
            ticking: false,
            start: Instant::now(),
            seed,
        }
    }

    /// A number in 0..1 (xorshift; good enough for scattering emotes).
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % 10_000) as f32 / 10_000.
    }

    /// Sends one emote up (dropped when the screen is already busy).
    pub(super) fn add(&mut self, url: SharedString, side: u32, cx: &mut Context<Self>) {
        if self.items.len() >= MAX {
            return;
        }
        let floater = Floater {
            url,
            born: Instant::now(),
            life_ms: 3000. + self.random() * 1200.,
            x: 0.08 + self.random() * 0.8,
            rise: 0.45 + self.random() * 0.3,
            sway: 8. + self.random() * 18.,
            sway_speed: 1.5 + self.random() * 2.,
            size: 26. + self.random() * 12.,
            side,
        };
        self.items.push(floater);
        if !self.ticking {
            self.ticking = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    let more = this.update(cx, |layer, cx| {
                        layer
                            .items
                            .retain(|f| f.born.elapsed().as_secs_f32() * 1000. < f.life_ms);
                        cx.notify();
                        layer.ticking = !layer.items.is_empty();
                        layer.ticking
                    });
                    if !matches!(more, Ok(true)) {
                        return;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }
}

impl Render for FloatingLayer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut layer = div().absolute().inset_0().overflow_hidden();
        let clock = self.start.elapsed().as_millis() as u64;
        for f in &self.items {
            let Some(frames) = frames::peek(&f.url, f.side) else {
                continue;
            };
            let age = f.born.elapsed().as_secs_f32() * 1000.;
            let t = (age / f.life_ms).clamp(0., 1.);
            // Eases out as it rises; fades in quickly, out over the last stretch.
            let up = 1. - (1. - t) * (1. - t);
            let alpha = (age / 200.).min(1.) * ((f.life_ms - age) / FADE_MS).clamp(0., 1.) * 0.85;
            let sway = (age / 1000. * f.sway_speed).sin() * f.sway;
            layer = layer.child(
                img(frames.at(clock))
                    .absolute()
                    .left(relative(f.x))
                    .bottom(relative(0.04 + up * f.rise))
                    .ml(px(sway))
                    .h(px(f.size))
                    .max_w(px(f.size * 3.))
                    .opacity(alpha),
            );
        }
        layer
    }
}
