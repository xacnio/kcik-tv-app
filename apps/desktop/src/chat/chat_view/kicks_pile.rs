//! Kick's coin pile for a big Kicks gift: coins rain into a heap as high as the amount, it sinks, and repeats.
//! Cheap on purpose: one coin texture drawn many times, each coin computed from the time alone (no state, no
//! allocation), and only this small view redraws each frame.

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    Bounds, ContentMask, Context, Corners, IntoElement, ParentElement, Render, RenderImage, Styled,
    Window, canvas, div, point, px, size,
};

/// A coin's size on screen.
const COIN: f32 = 20.;
/// Each coin's fall, and how far apart the first and the last start (bottom rows first).
const DROP: f32 = 0.55;
const SPREAD: f32 = 1.15;
/// The heap stays this long once down, then sinks away for `SINK`, and the stage stays empty for `REST`.
const HOLD: f32 = 1.2;
const SINK: f32 = 0.45;
const REST: f32 = 0.25;
const FALL: f32 = DROP + SPREAD;
const CYCLE: f32 = FALL + HOLD + SINK + REST;

pub struct KicksPile {
    /// The coin's picture (Kick's smallest gift).
    coin: String,
    /// How full the stage gets (0-1).
    fill: f32,
    started: Instant,
}

impl KicksPile {
    pub fn new() -> Self {
        KicksPile {
            coin: String::new(),
            fill: 0.,
            started: Instant::now(),
        }
    }

    /// Shows a heap `fill` high (0-1) of `coin`; a new height rains down again from the start.
    pub fn set(&mut self, coin: &str, fill: f32, cx: &mut Context<Self>) {
        if coin != self.coin {
            self.coin = coin.to_string();
        }
        if (fill - self.fill).abs() > 0.001 {
            self.fill = fill.clamp(0., 1.);
            self.started = Instant::now();
            cx.notify();
        }
    }
}

/// A fixed pseudo-random number in 0..1 for coin `i` and `salt` (the same every frame).
fn noise(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.
}

fn paint_pile(
    bounds: Bounds<gpui::Pixels>,
    t: f32,
    fill: f32,
    image: &Arc<RenderImage>,
    window: &mut Window,
) {
    let t = t % CYCLE;
    if t > FALL + HOLD + SINK {
        return;
    }
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let step = COIN * 0.92;
    let row_h = COIN * 0.78;
    let cols = (((w - COIN * 0.5) / step).floor() as u32).max(1);
    let max_rows = ((h - COIN) / row_h).floor() as u32 + 1;
    let rows = ((max_rows as f32 * fill).ceil() as u32).clamp(1, max_rows);
    // Sinking away: the whole heap goes down out of the stage.
    let sink = ((t - FALL - HOLD) / SINK).clamp(0., 1.);
    let sunk = sink * sink * (h + COIN);
    let corners = Corners::default();
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        for r in 0..rows {
            let top_row = r + 1 == rows;
            for c in 0..cols {
                let i = r * cols + c;
                // The top of the heap is ragged.
                if top_row && noise(i, 7) < 0.35 {
                    continue;
                }
                let delay = r as f32 / rows as f32 * (SPREAD - 0.35) + noise(i, 1) * 0.35;
                let fallen = ((t - delay) / DROP).clamp(0., 1.);
                if fallen <= 0. {
                    continue;
                }
                let x_rest = c as f32 * step
                    + if r % 2 == 1 { step * 0.5 } else { 0. }
                    + (noise(i, 3) - 0.5) * 4.;
                let y_rest = h - COIN - r as f32 * row_h + (noise(i, 5) - 0.5) * 3.;
                let y_from = -COIN - noise(i, 11) * h * 0.6;
                // Falling as under gravity, drifting a little sideways on the way.
                let y = y_from + (y_rest - y_from) * fallen * fallen + sunk;
                let x = x_rest + (1. - fallen) * (noise(i, 13) - 0.5) * 14.;
                let at = bounds.origin + point(px(x), px(y));
                let _ = window.paint_image(
                    Bounds::new(at, size(px(COIN), px(COIN))),
                    corners,
                    image.clone(),
                    0,
                    false,
                );
            }
        }
    });
}

impl Render for KicksPile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let image = crate::ui::images::still(&self.coin, COIN * 2., cx)
            .and_then(|image| image.use_render_image(window, cx));
        // Only this view is drawn again, each frame while it is on screen.
        window.request_animation_frame();
        let (t, fill) = (self.started.elapsed().as_secs_f32(), self.fill);
        div().size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    if let Some(image) = &image {
                        paint_pile(bounds, t, fill, image, window);
                    }
                },
            )
            .size_full(),
        )
    }
}
