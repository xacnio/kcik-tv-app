//! The ~2.4 s welcome animation over the blurred app: the logo rises, glows and a light passes over it.
//! Nothing flashes (light-sensitive users); skipped when Windows' "Animation effects" are off.

use crate::root::Root;
use gpui::{
    Bounds, BoxShadow, Context, Corners, DispatchPhase, HitboxBehavior, Hsla, MouseDownEvent,
    Pixels, Render, Subscription, WeakEntity, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use std::time::Instant;

/// The timeline below is in design ms, played this much faster.
const SPEED: f32 = 1.8;
const RISE: (f32, f32) = (250., 1450.);
const SETTLE: (f32, f32) = (1050., 2100.);
const SWEEP: (f32, f32) = (1500., 2300.);
/// The blur and dimming clear a little before the logo fades.
const CLEAR: (f32, f32) = (3300., 4300.);
const FADE: (f32, f32) = (3500., 4300.);
const END: f32 = 4300.;

/// The logo's K as rows of cells (columns 0-7, 9 rows), mirrored as in the app's icon.
const ROWS: [(u8, u8); 9] = [
    (5, 7),
    (4, 7),
    (3, 7),
    (3, 6),
    (3, 5),
    (3, 6),
    (3, 7),
    (4, 7),
    (5, 7),
];

fn filled(col: i32, row: i32) -> bool {
    if !(0..9).contains(&row) || !(0..8).contains(&col) {
        return false;
    }
    // Unmirrored, the stem is columns 0 to 2 and the arms `ROWS[row]`.
    let c = 7 - col;
    let (a, b) = ROWS[row as usize];
    c <= 2 || (a as i32..=b as i32).contains(&c)
}

/// One row's runs of cells, mirrored: (first column, last column).
fn runs(row: usize) -> Vec<(i32, i32)> {
    let (a, b) = ROWS[row];
    let unmirrored = if a == 3 {
        vec![(0, b as i32)]
    } else {
        vec![(0, 2), (a as i32, b as i32)]
    };
    unmirrored
        .into_iter()
        .map(|(c0, c1)| (7 - c1, 7 - c0))
        .collect()
}

/// Whether the welcome is due at this start; marks it seen.
pub fn due() -> bool {
    if !animations_on() {
        return false;
    }
    let first = crate::system::prefs::intro_first_start();
    crate::system::prefs::set_intro_seen();
    // `--intro` (hidden, for testing) plays it regardless.
    first || crate::system::prefs::intro_every_start() || std::env::args().any(|a| a == "--intro")
}

/// Windows' "Animation effects" (Settings › Accessibility › Visual effects).
#[cfg(windows)]
fn animations_on() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut on = windows::core::BOOL(1);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || on.as_bool()
}

#[cfg(not(windows))]
fn animations_on() -> bool {
    true
}

pub struct Intro {
    root: WeakEntity<Root>,
    /// The timeline position, in design ms.
    clock: f32,
    last: Option<Instant>,
    _keys: Subscription,
}

impl Intro {
    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.entity().downgrade();
        let window_id = window.window_handle().window_id();
        // Before anything else sees it: the key only ends the welcome.
        let keys = cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle().window_id() != window_id {
                return;
            }
            if me.update(cx, |intro, cx| intro.skip(cx)).is_ok() {
                cx.stop_propagation();
            }
        });
        Intro {
            root,
            clock: 0.,
            last: None,
            _keys: keys,
        }
    }

    /// Advances by at most one 30 fps frame, so a stalled start slows the welcome instead of skipping it.
    fn tick(&mut self) -> f32 {
        let now = Instant::now();
        if let Some(last) = self.last {
            self.clock += (now - last).as_secs_f32().min(1. / 30.) * 1000. * SPEED;
        }
        self.last = Some(now);
        self.clock
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        if self.clock < FADE.0 {
            self.clock = FADE.0;
            cx.notify();
        }
    }
}

impl Render for Intro {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tick();
        if t >= END {
            let root = self.root.clone();
            cx.defer(move |cx| {
                let _ = root.update(cx, |root, cx| root.end_intro(cx));
            });
            return div().into_any_element();
        }
        window.request_animation_frame();
        let me = cx.entity().downgrade();
        let fullscreen = self
            .root
            .upgrade()
            .is_some_and(|root| root.read(cx).player_fullscreen(cx));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
                    move |bounds, hitbox, window, _| {
                        paint(bounds, t, window);
                        window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                                let _ = me.update(cx, |intro, cx| intro.skip(cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
            // The bare title bar keeps the window movable; it fades with the blur onto the real bar,
            // whose logo and buttons sit at the same places.
            .when(!fullscreen, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .opacity(1. - ease_in_out(span(t, FADE)))
                        .child(Root::intro_bar(window)),
                )
            })
            .into_any_element()
    }
}

fn span(t: f32, (a, b): (f32, f32)) -> f32 {
    ((t - a) / (b - a)).clamp(0., 1.)
}
fn ease_out5(x: f32) -> f32 {
    1. - (1. - x).powi(5)
}
fn ease_in_out(x: f32) -> f32 {
    if x < 0.5 {
        4. * x * x * x
    } else {
        1. - (-2. * x + 2.).powi(3) / 2.
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    gpui::Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: a.clamp(0., 1.),
    }
    .into()
}

/// The logo's green from top (0) to bottom (1): lighter above, deeper below.
fn body_color(f: f32, a: f32) -> Hsla {
    let stops = [
        (0., (141., 255., 92.)),
        (0.45, (83., 252., 24.)),
        (1., (54., 200., 12.)),
    ];
    let f = f.clamp(0., 1.);
    let i = if f <= stops[1].0 { 0 } else { 1 };
    let (f0, c0) = stops[i];
    let (f1, c1) = stops[i + 1];
    let k = (f - f0) / (f1 - f0);
    let mix = |x: f32, y: f32| (x + (y - x) * k) as u8;
    rgba(mix(c0.0, c1.0), mix(c0.1, c1.1), mix(c0.2, c1.2), a)
}

/// A glow coming in from outside one edge; `outside` is a strip just past it.
fn edge(window: &mut Window, outside: Bounds<Pixels>, sigma: f32, a: f32) {
    let shadow = BoxShadow {
        color: rgba(83, 252, 24, a),
        offset: point(px(0.), px(0.)),
        blur_radius: px(sigma),
        spread_radius: px(0.),
    };
    window.paint_shadows(outside, Corners::default(), &[shadow]);
}

fn paint(bounds: Bounds<Pixels>, t: f32, window: &mut Window) {
    let (w, s) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let cx = x0 + w / 2.;
    let rise = ease_out5(span(t, RISE));
    let out = ease_in_out(span(t, FADE));
    let on = 1. - out;
    let land = span(t, SETTLE);
    let flare = if land > 0. && land < 1. {
        (std::f32::consts::PI * land.powf(0.6)).sin()
    } else {
        0.
    };
    let kh = s * 0.17 * (0.85 + 0.15 * rise);
    let ky = y0 + s * 0.5 + (1. - rise) * s * 0.08;

    // The app behind: blurred and dimmed from the first frame, clearing at the end.
    let blur = s * 0.022 * (1. - ease_in_out(span(t, CLEAR)));
    window.paint_backdrop_blur(bounds, Corners::default(), px(blur));
    window.paint_quad(gpui::fill(bounds, rgba(2, 4, 3, 0.74 * on)));

    // The window's edges, breathing slowly.
    let breathe = 0.85 + 0.15 * (t / 500.).sin();
    let strip = s * 0.4;
    let wide = Bounds::new(
        point(px(x0 - w * 0.1), px(y0 + s)),
        size(px(w * 1.2), px(strip)),
    );
    edge(window, wide, s * 0.08, 0.4 * breathe * on);
    let top = Bounds::new(
        point(px(x0 - w * 0.1), px(y0 - strip)),
        size(px(w * 1.2), px(strip)),
    );
    edge(window, top, s * 0.035, 0.12 * breathe * on);
    let left = Bounds::new(
        point(px(x0 - strip), px(y0 - s * 0.1)),
        size(px(strip), px(s * 1.2)),
    );
    edge(window, left, w * 0.017, 0.16 * breathe * on);
    let right = Bounds::new(
        point(px(x0 + w), px(y0 - s * 0.1)),
        size(px(strip), px(s * 1.2)),
    );
    edge(window, right, w * 0.017, 0.16 * breathe * on);

    if rise <= 0. {
        return;
    }
    let la = (rise * 1.4).min(1.) * on;
    // Every edge on a device pixel and no overlaps, so nothing seams or shows through as it fades.
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    let cell = kh / 9.;
    let (kx, ky0) = (cx - 4. * cell, ky - 4.5 * cell);
    let xs: [f32; 9] = std::array::from_fn(|c| snap(kx + c as f32 * cell));
    let ys: [f32; 10] = std::array::from_fn(|r| snap(ky0 + r as f32 * cell));
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0)))
    };
    let run_bounds = |row: usize, (c0, c1): (i32, i32)| {
        rect(xs[c0 as usize], ys[row], xs[c1 as usize + 1], ys[row + 1])
    };
    // A faint glow cell by cell so the notches stay dark; gone before the logo fades so overlaps never show.
    let glow = kh * (0.04 + 0.03 * flare);
    let glow_a = 0.18 * la * (1. - ease_in_out(span(t, (FADE.0 - 300., FADE.0 + 100.))));
    if glow_a > 0.002 {
        for row in 0..9 {
            for run in runs(row) {
                let shadow = BoxShadow {
                    color: rgba(83, 252, 24, glow_a),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(glow),
                    spread_radius: px(0.),
                };
                window.paint_shadows(run_bounds(row, run), Corners::default(), &[shadow]);
            }
        }
    }
    let height = ys[9] - ys[0];
    for row in 0..9 {
        let f0 = (ys[row] - ys[0]) / height;
        let f1 = (ys[row + 1] - ys[0]) / height;
        for run in runs(row) {
            let fill = linear_gradient(
                180.,
                linear_color_stop(body_color(f0, la), 0.),
                linear_color_stop(body_color(f1, la), 1.),
            );
            window.paint_quad(gpui::fill(run_bounds(row, run), fill));
        }
    }
    // A bright rim along the top of every uncovered stretch of cells.
    let rim = (kh * 0.014 * scale).round().max(1.) / scale;
    for row in 0..9i32 {
        let mut col = 0;
        while col < 8 {
            if filled(col, row) && !filled(col, row - 1) {
                let first = col;
                while col < 8 && filled(col, row) && !filled(col, row - 1) {
                    col += 1;
                }
                let y = ys[row as usize];
                window.paint_quad(gpui::fill(
                    rect(xs[first as usize], y, xs[col as usize], y + rim),
                    rgba(230, 255, 215, 0.4 * la),
                ));
            } else {
                col += 1;
            }
        }
    }
    // A slanted light kept inside the logo, drawn one device row at a time so its edge is smooth, not stepped.
    let sw = span(t, SWEEP);
    if sw > 0. && sw < 1. {
        let x = cx - kh + ease_in_out(sw) * kh * 2.;
        let half = kh * 0.5;
        let peak = 0.75 * la;
        let alpha_at = |xc: f32, at: f32| peak * (1. - (at - xc).abs() / half).max(0.);
        let line = 1. / scale;
        for row in 0..9 {
            let lines = ((ys[row + 1] - ys[row]) * scale).round() as i32;
            for i in 0..lines {
                let y = ys[row] + i as f32 * line;
                let xc = snap(x - (y + line / 2. - ky) * 1.136);
                for (c0, c1) in runs(row) {
                    let (xa, xb) = (xs[c0 as usize], xs[c1 as usize + 1]);
                    // The rising half, then the falling half, each cut to the run.
                    for (l, r) in [(xc - half, xc), (xc, xc + half)] {
                        let (l, r) = (l.max(xa), r.min(xb));
                        if r - l > 0.01 {
                            let fill = linear_gradient(
                                90.,
                                linear_color_stop(rgba(255, 255, 255, alpha_at(xc, l)), 0.),
                                linear_color_stop(rgba(255, 255, 255, alpha_at(xc, r)), 1.),
                            );
                            window.paint_quad(gpui::fill(rect(l, y, r, y + line), fill));
                        }
                    }
                }
            }
        }
    }
}
