//! A live card plays Kick's muted, looped `preview.mp4` over its picture while hovered; one plays at a time.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, px, relative,
};
use kciktv_player::{AudioOutput, Options, Player, State};

use crate::player::player_view as pv;
use crate::ui::theme;

/// Rested on this long before it plays (passing over a grid plays nothing).
const DELAY: Duration = Duration::from_millis(450);

#[derive(Clone)]
struct Hovered {
    /// The card's id (unique on the page: the same stream can be on it twice).
    key: SharedString,
    channel_id: i64,
    since: Instant,
}

thread_local! {
    static HOVER: RefCell<Option<Hovered>> = const { RefCell::new(None) };
    static VIEW: RefCell<Option<Entity<PreviewView>>> = const { RefCell::new(None) };
}

/// A card's hover changed: its preview starts after [`DELAY`], and stops as soon as the mouse leaves.
pub fn hover(key: SharedString, channel_id: i64, hovered: bool, cx: &mut App) {
    if channel_id <= 0 {
        return;
    }
    if hovered {
        let fresh = HOVER.with(|h| {
            let mut h = h.borrow_mut();
            if h.as_ref().is_some_and(|h| h.key == key) {
                return false;
            }
            *h = Some(Hovered {
                key,
                channel_id,
                since: Instant::now(),
            });
            true
        });
        if fresh {
            // Cards are cached: redraw after the delay so the hovered one picks up its preview.
            cx.spawn(async move |cx| {
                cx.background_executor().timer(DELAY).await;
                let _ = cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
    } else {
        let left = HOVER.with(|h| {
            let mut h = h.borrow_mut();
            if h.as_ref().is_some_and(|h| h.key == key) {
                *h = None;
                true
            } else {
                false
            }
        });
        if left {
            close(cx);
        }
    }
}

/// Stops the preview (the mouse left, a card was opened, the page changed).
pub fn close(cx: &mut App) {
    let was = HOVER.with(|h| h.borrow_mut().take()).is_some();
    let playing = VIEW.with(|v| v.borrow().clone());
    if let Some(view) = playing {
        view.update(cx, |v, _| v.stop());
    }
    if was {
        cx.refresh_windows();
    }
}

/// Card `key`'s preview over its picture (corners rounded by `radius`), once the mouse has rested there.
pub fn over(key: &str, radius: f32, cx: &mut App) -> Option<AnyElement> {
    let hovered = HOVER.with(|h| h.borrow().clone())?;
    if hovered.key.as_ref() != key || hovered.since.elapsed() < DELAY {
        return None;
    }
    let view = VIEW.with(|v| v.borrow().clone()).unwrap_or_else(|| {
        let view = cx.new(|_| PreviewView::default());
        VIEW.with(|v| *v.borrow_mut() = Some(view.clone()));
        view
    });
    view.update(cx, |v, cx| {
        v.radius = radius;
        v.show(&hovered, cx)
    });
    Some(div().absolute().inset_0().child(view).into_any_element())
}

#[derive(Default)]
struct PreviewView {
    key: Option<SharedString>,
    player: Option<Player>,
    /// Bumped with each preview (its picture fades in once).
    generation: u64,
    radius: f32,
    clock: pv::SmoothClock,
}

impl PreviewView {
    fn show(&mut self, hovered: &Hovered, cx: &mut Context<Self>) {
        if self.key.as_ref() == Some(&hovered.key) {
            return;
        }
        self.stop();
        let options = Options {
            audio: AudioOutput::Disabled,
            muted: true,
            min_buffer: Duration::from_millis(200),
            ..Default::default()
        };
        let url = format!(
            "https://web.kick.com/api/v1/channels/{}/preview.mp4",
            hovered.channel_id
        );
        self.player = Some(pv::open_file(&url, options));
        self.key = Some(hovered.key.clone());
        self.generation += 1;
        cx.notify();
    }

    fn stop(&mut self) {
        self.key = None;
        self.clock.reset();
        pv::stop_player(self.player.take(), None);
    }
}

impl Render for PreviewView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let Some(player) = &self.player else {
            return div().into_any_element();
        };
        if player.state() == State::Ended {
            player.seek(0.);
            player.resume();
        }
        let Some(picture) = pv::texture(Some(player)) else {
            // Still opening (the picture under it shows meanwhile): look again soon.
            window.request_animation_frame();
            return div().into_any_element();
        };
        // The progress line moves with every frame.
        pv::draw_each_frame(window);
        let (position, duration) = (player.position(), player.duration());
        let progress = match (position, duration.filter(|d| *d > 0.)) {
            (Some(at), Some(of)) => (self.clock.at(at) / of) as f32,
            _ => 0.,
        }
        .clamp(0., 1.);
        div()
            .absolute()
            .inset_0()
            .child(pv::stage_picture(
                picture,
                window,
                self.radius,
                ("card-preview", self.generation as usize),
            ))
            // How far the preview has played.
            .child(
                div()
                    .absolute()
                    .left(px(self.radius))
                    .right(px(self.radius))
                    .bottom_0()
                    .h(px(2.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(pv::white(0.18))
                    .child(div().h_full().w(relative(progress)).bg(theme::accent())),
            )
            .into_any_element()
    }
}
