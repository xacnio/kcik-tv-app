//! Opening a stream from its picture: the clicked picture grows into the player's place, then fades into it.
//! Pictures mark where they were drawn ([`spot`]); opening takes the one under the mouse ([`take`]) and the
//! root draws the flight ([`layer`]).

use crate::{ui::images, player::player_view as pv, ui::theme, ui::titlebar};
use gpui::{AnyElement, App, Bounds, ObjectFit, Pixels, Point, Window, div, img, prelude::*, px};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The whole flight: growing (most of it), then fading into the player.
pub const DURATION: Duration = Duration::from_millis(520);
/// The share of it spent growing.
const GROW: f32 = 0.7;

thread_local! {
    /// Where each stream's pictures were last drawn, with their address (a stream can be on the page twice).
    static SPOTS: RefCell<HashMap<String, Vec<(Bounds<Pixels>, String)>>> = RefCell::new(HashMap::new());
    /// A stream about to open from a button: the flight starts from its picture and shows it playing.
    static ARMED: RefCell<Option<(String, Option<pv::Picture>)>> = const { RefCell::new(None) };
}

/// The next opening of `slug` flies from its picture wherever the mouse is, showing `live` if given.
pub fn arm(slug: &str, live: Option<pv::Picture>) {
    ARMED.with(|a| *a.borrow_mut() = Some((slug.to_string(), live)));
}

/// A stream's picture marks its place (an empty layer over it that only notes its bounds when laid out).
pub fn spot(slug: &str, url: &str) -> impl IntoElement {
    let (slug, url) = (slug.to_string(), url.to_string());
    gpui::canvas(
        move |bounds, _, _| {
            SPOTS.with(|spots| {
                let mut spots = spots.borrow_mut();
                if spots.len() > 400 {
                    spots.clear();
                }
                let list = spots.entry(slug.clone()).or_default();
                list.retain(|(b, _)| *b != bounds);
                list.insert(0, (bounds, url.clone()));
                list.truncate(4);
            })
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A stream opening: the picture's place and address.
pub struct Zoom {
    from: Bounds<Pixels>,
    url: String,
    /// The stream playing in it (instead of its still picture).
    live: Option<pv::Picture>,
    start: Instant,
}

/// The picture of `slug` under the mouse, if drawn. Clears all marks (the page is left).
pub fn take(slug: &str, mouse: Point<Pixels>) -> Option<Zoom> {
    let armed = ARMED
        .with(|a| a.borrow_mut().take())
        .filter(|(s, _)| s == slug);
    let found = SPOTS.with(|spots| {
        let mut spots = spots.borrow_mut();
        let found = spots.get(slug).and_then(|list| {
            list.iter()
                .find(|(b, _)| armed.is_some() || b.contains(&mouse))
                .cloned()
        });
        spots.clear();
        found
    });
    let (from, url) = found?;
    let live = armed.and_then(|(_, live)| live);
    if live.is_none() {
        images::ready(&url)?;
    }
    Some(Zoom {
        from,
        url,
        live,
        start: Instant::now(),
    })
}

impl Zoom {
    pub fn done(&self) -> bool {
        self.start.elapsed() >= DURATION
    }
}

/// The flight this frame (`None` once ended); the player's place mirrors the watch page's layout.
pub fn layer(zoom: &Zoom, window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
    if zoom.done() {
        return None;
    }
    window.request_animation_frame();
    let t = zoom.start.elapsed().as_secs_f32() / DURATION.as_secs_f32();
    let grow = (t / GROW).min(1.);
    // Ease out (quintic): it leaves fast and lands softly.
    let e = 1. - (1. - grow).powi(5);
    let fade = ((t - GROW) / (1. - GROW)).clamp(0., 1.);

    let viewport = window.viewport_size();
    let vh = f32::from(viewport.height);
    let stage_w = pv::stage_width(window, true, crate::player::watch::chat_width(window));
    let stage_h = (stage_w * 9. / 16.)
        .min(vh - titlebar::HEIGHT - 2. * pv::PAGE_GAP)
        .max(200.);
    // The picture fits the stage (16:9, centred).
    let pic_w = stage_w.min(stage_h * 16. / 9.);
    let pic_h = pic_w * 9. / 16.;
    let to_x = theme::sidebar_page_w(window) + pv::PAGE_GAP + (stage_w - pic_w) / 2.;
    let to_y = titlebar::HEIGHT + pv::PAGE_GAP + (stage_h - pic_h) / 2.;

    let from = zoom.from;
    let lerp = |a: f32, b: f32| a + (b - a) * e;
    let x = lerp(f32::from(from.origin.x), to_x);
    let y = lerp(f32::from(from.origin.y), to_y);
    let w = lerp(f32::from(from.size.width), pic_w);
    let h = lerp(f32::from(from.size.height), pic_h);
    let radius = lerp(8., pv::stage_radius(false));
    let layer = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(radius))
        .overflow_hidden()
        .opacity(1. - fade);
    // The stream itself when it's playing (it goes on under, on the page), else its picture.
    let layer = match (&zoom.live, images::ready(&zoom.url)) {
        (Some(live), _) => layer
            .bg(gpui::rgb(0x000000))
            .child(pv::picture(live.clone(), window)),
        (None, Some(image)) => layer.child(
            img(image)
                .size_full()
                .rounded(px(radius))
                .object_fit(ObjectFit::Cover),
        ),
        (None, None) => return None,
    };
    Some(
        gpui::deferred(div().absolute().inset_0().child(layer))
            .with_priority(3)
            .into_any_element(),
    )
}
